//! The persistent plug-in registry and the providers that hand plug-ins to the mixer (phases B, C, H, J, K, L).
//!
//! * **Live**: instances are keyed by `(track id, effect id)` and survive renderer rebuilds (every edit rebuilds the
//!   renderer). A rebuild asks the provider for each plug-in effect; the provider reuses the existing instance, so settings,
//!   held notes and DSP state are not lost.
//! * **Offline**: a separate provider creates independent instances (never the live ones) for an export / render.
//! * **Where they run**: both kinds in worker processes ([`Backend::OutOfProcess`]). A registry runs nothing until a backend
//!   was chosen; in-process hosting happens only when it was asked for.
//! * **State**: instances are created from the project's saved state; [`PluginRegistry::capture_state`] writes the live
//!   state back into the project before saving. Unknown fields of the project's plug-in object are never discarded.

use crate::catalog::Catalog;
use crate::effect::HostedEffect;
use crate::entry::{start_reaper, EntryInfo, Key, PluginEntry};
use crate::probe;
use crate::processor::{BackendStats, LocalProcessor, PluginProcessor};
use crate::remote::{CancelCheck, RemoteProcessor, RemoteSettings, StartError};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use yamaar_core::limits::CHUNK_FRAMES;
use yamaar_core::plugin_formats::{cannot_load, Format, Os};
use yamaar_engine::probe::Memory;
use yamaar_engine::{HostedFx, HostedRequest, PluginProvider};
use yamaar_model::reorder::PluginTraits;
use yamaar_model::{Effect, EffectKind, Project};
use yamaar_plugin_host::project_ref::HostedPluginRef;
use yamaar_plugin_host::state::PluginState;
use yamaar_plugin_host::vst3::abi::{
    Tuid, RESTART_IO_CHANGED, RESTART_LATENCY_CHANGED, RESTART_RELOAD_COMPONENT,
};
use yamaar_plugin_host::vst3::module::Module;
use yamaar_plugin_host::vst3::params::ParameterDesc;
use yamaar_plugin_host::vst3::prepare::ProcessSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct Message {
    pub level: Level,
    pub key: Option<Key>,
    pub text: String,
}

/// Retiring instances kept at most, and the longest one is kept.
const MOST_RETIRING: usize = 64;
const RETIRE_LIMIT: Duration = Duration::from_secs(90);

/// How many [`PluginRegistry::service`] passes keep re-reading a plug-in's latency after one of its parameters changed.
const WATCH_PASSES: u32 = 8;

/// Where an offline instance gets its settings from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfflineState {
    /// Exactly what the project file holds (repeatable).
    FromProject,
    /// What the live instance sounds like right now (including unsaved tweaks), else the project's.
    FromLive,
}

/// What [`PluginRegistry::service`] found.
#[derive(Debug, Default)]
pub struct ServiceReport {
    /// A plug-in's latency changed: the renderer must be rebuilt so delay compensation is recomputed.
    pub rebuild_needed: bool,
    /// Values the plug-ins changed themselves (their own editor): key, parameter id, normalised value.
    pub edits: Vec<(Key, u32, f64)>,
    /// Instances whose worker went down in this pass (their bundle is now a suspect in the scan list).
    pub crashed: Vec<Key>,
    /// Something a plug-in holds changed and is not in the project yet (its editor, a restart request): the project counts as
    /// unsaved.
    pub touched: bool,
    /// Restart requests the host does not act on (key, flags).
    pub unsupported_restarts: Vec<(Key, u32)>,
}

/// A snapshot of one entry's counters.
#[derive(Clone, Debug)]
pub struct EntryReport {
    pub name: String,
    pub instrument: bool,
    pub latency: u32,
    /// Channels of the side-chain (key) input the plug-in activated; 0 = none.
    pub key_channels: u32,
    pub key_capable: bool,
    pub blocks: u64,
    pub busy_skips: u64,
    pub errors: u64,
    pub dropped_events: u64,
    pub unmapped_events: u64,
    pub faulted: bool,
    pub installed: bool,
    /// How often saving had to hand waiting parameter values to the plug-in itself (one frame of silence each). It stays 0
    /// while blocks are flowing.
    pub parameter_flushes: u64,
    pub isolation: &'static str,
    /// Counters of the out-of-process backend (`None` in-process).
    pub backend: Option<BackendStats>,
}

/// Where plug-ins run, live and in renders alike.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Backend {
    /// In this process (CP09d), only when the user asked for it. A crash in a plug-in ends the application.
    InProcess,
    /// In a `yamaar-plugin-worker audio` process per plug-in instance (CP09f). Chosen explicitly; a failure to start the worker
    /// is an error for that plug-in, never a silent switch to in-process processing.
    OutOfProcess { worker: PathBuf },
    /// No usable worker program (missing, not startable, from another build), and the user did not ask for in-process hosting:
    /// plug-ins are **not loaded at all**, for playback or for a render. Loading third-party code inside the application without
    /// being asked would let a crash in the plug-in end the program, so every instance is refused with `reason`, which says
    /// what to do.
    Unavailable { reason: String },
}

impl Backend {
    /// What to tell the user when no live plug-in can be loaded; `None` while plug-ins can run.
    pub fn unavailable_reason(&self) -> Option<&str> {
        match self {
            Backend::Unavailable { reason } => Some(reason),
            _ => None,
        }
    }
}

pub struct PluginRegistry {
    backend: Mutex<Backend>,
    entries: Mutex<HashMap<Key, Arc<PluginEntry>>>,
    parked: Mutex<HashMap<Key, (Tuid, PluginState)>>,
    /// Instances the project no longer uses that a renderer may still be playing out (their tails). Control thread only.
    retiring: Mutex<Vec<(Arc<PluginEntry>, Instant)>>,
    catalog: Mutex<Catalog>,
    messages: Mutex<Vec<Message>>,
    epoch: AtomicU64,
    /// Inserts the last build could not load a plug-in for: name and reason.
    refused: Mutex<HashMap<Key, (String, String)>>,
    /// Which project the instances belong to (see [`PluginRegistry::new_project`]).
    generation: AtomicU64,
    probes: Mutex<Probes>,
    /// A second instance failed and the running one was kept (until asked for).
    fell_back: AtomicBool,
    // declared last: modules stay loaded until every instance is gone
    modules: Mutex<HashMap<PathBuf, Arc<Module>>>,
}

/// Measurements of how long plug-ins remember (see [`crate::probe`]).
#[derive(Default)]
struct Probes {
    wanted: Vec<probe::Request>,
    queue: VecDeque<probe::Request>,
    /// Whether a thread is taking from the queue.
    measuring: bool,
    known: HashMap<probe::Name, Memory>,
    threads: Vec<std::thread::JoinHandle<()>>,
    stop: Arc<AtomicBool>,
}

/// Answers kept at most.
const MOST_KNOWN: usize = 256;

/// A setting of a second instance changed while it warms: how long it remembers was measured with the old one.
fn forget_memory(e: &PluginEntry, id: u32) {
    let warming = e.heard.lock().is_ok_and(|h| h.strong_count() > 0);
    if warming && e.params.iter().any(|p| p.id == id && !p.read_only()) {
        e.status.memory.forget();
    }
}

/// Gives a value to the instances that are still heard while `e` warms beside them.
fn set_heard(e: &PluginEntry, id: u32, value: f64) {
    let mut beside = e.heard.lock().unwrap_or_else(|x| x.into_inner()).upgrade();
    while let Some(old) = beside {
        old.handle.set_normalized(id, value);
        beside = old
            .heard
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .upgrade();
    }
}

/// What a project's hosted plug-in effect says about itself (for the mixer / device views).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedSummary {
    /// Class id, 32 hex digits ("" when the record is not one of ours).
    pub uid: String,
    pub name: String,
    pub vendor: String,
    pub instrument: bool,
    /// As the project names it ("VST3", "LV2", "AU").
    pub format: String,
}

/// The plug-in reference stored in a project effect, if it has one.
pub fn hosted_summary(effect: &Effect) -> Option<HostedSummary> {
    let r = HostedPluginRef::read(&effect.raw)?;
    let uid = r.identifier.rsplit('-').next().unwrap_or("");
    let uid = if uid.len() == 32 && uid.is_ascii() {
        uid.to_string()
    } else {
        String::new()
    };
    Some(HostedSummary {
        uid,
        name: if r.description.is_empty() {
            effect.name.clone()
        } else {
            r.description
        },
        vendor: r.manufacturer,
        instrument: r.instrument,
        format: r.format,
    })
}

pub fn parse_uid(hex: &str) -> Option<Tuid> {
    if hex.len() != 32 || !hex.is_ascii() {
        return None;
    }
    let mut id = [0u8; 16];
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(id)
}

impl PluginRegistry {
    /// Chooses where plug-ins created from now on run (existing instances keep theirs).
    pub fn set_backend(&self, b: Backend) {
        *self.backend.lock().unwrap_or_else(|e| e.into_inner()) = b;
    }
    pub fn backend(&self) -> Backend {
        self.backend
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn new(catalog: Catalog) -> Arc<PluginRegistry> {
        start_reaper();
        let r = PluginRegistry {
            backend: Mutex::new(Backend::Unavailable {
                reason: "no plug-in backend was chosen (see `choose_backend`)".into(),
            }),
            entries: Mutex::new(HashMap::new()),
            parked: Mutex::new(HashMap::new()),
            retiring: Mutex::new(Vec::new()),
            catalog: Mutex::new(catalog),
            messages: Mutex::new(Vec::new()),
            epoch: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            refused: Mutex::new(HashMap::new()),
            probes: Mutex::new(Probes::default()),
            fell_back: AtomicBool::new(false),
            modules: Mutex::new(HashMap::new()),
        };
        if let Some(n) = r
            .catalog
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .load_note
            .clone()
        {
            r.say(Level::Warning, None, format!("scan list: {n}"));
        }
        Arc::new(r)
    }

    /// A warning for the user (shown with the other plug-in messages).
    pub fn warn(&self, text: String) {
        self.say(Level::Warning, None, text);
    }

    /// An error for the user (shown with the other plug-in messages).
    pub fn error(&self, text: String) {
        self.say(Level::Error, None, text);
    }

    fn say(&self, level: Level, key: Option<Key>, text: String) {
        self.messages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Message { level, key, text });
    }

    /// Everything reported since the last call (state problems, faults, refusals, ...).
    pub fn take_messages(&self) -> Vec<Message> {
        let mut c = self.catalog.lock().unwrap_or_else(|e| e.into_inner());
        let errs: Vec<String> = std::mem::take(&mut c.write_errors);
        drop(c);
        for e in errs {
            self.say(Level::Warning, None, e);
        }
        std::mem::take(&mut *self.messages.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn with_catalog<R>(&self, f: impl FnOnce(&mut Catalog) -> R) -> R {
        f(&mut self.catalog.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn module_for(&self, bundle: &Path) -> Result<Arc<Module>, String> {
        let mut m = self.modules.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(x) = m.get(bundle) {
            return Ok(Arc::clone(x));
        }
        let module = Arc::new(Module::load(bundle)?);
        m.insert(bundle.to_path_buf(), Arc::clone(&module));
        Ok(module)
    }

    /// Builds an instance for an effect: gate, module, create, prepare, state. Returns the entry and warnings.
    fn instantiate(
        &self,
        key: Key,
        effect: &Effect,
        rate: u32,
        render: Option<&RenderLimits>,
        state_override: Option<PluginState>,
    ) -> Result<(PluginEntry, Vec<String>), Refusal> {
        let offline = render.is_some();
        let mut warnings = Vec::new();
        let pref = HostedPluginRef::read(&effect.raw)
            .ok_or_else(|| "the effect has no plug-in reference".to_string())?;
        let format = Format::from_name(&pref.format)
            .ok_or_else(|| format!("plug-in format '{}' is not supported", pref.format))?;
        if let Some(why) = cannot_load(Os::current(), format) {
            return Err(why.into());
        }
        let cid = pref.class_id().ok_or_else(|| {
            format!(
                "the plug-in identifier '{}' is not one this host understands (not saved by YamAarStudio)",
                pref.identifier
            )
        })?;
        let (class, loaded) = self.with_catalog(|c| {
            let uid = yamaar_plugin_host::vst3::abi::tuid_hex(&cid);
            match c.check(&uid) {
                Ok(class) => {
                    let fp = c.listed_fingerprint(&class.bundle);
                    Ok((class, fp))
                }
                // it was part of the sound until it crashed: a second try must not quietly render without it
                Err(text) => Err(Refusal {
                    ends_render: c.crashed_class(&uid),
                    text,
                }),
            }
        })?;
        let want_key = effect.sidechain_source().is_some();
        let settings = ProcessSettings {
            sample_rate: rate as f64,
            max_block: CHUNK_FRAMES as u32,
            offline,
        };
        let mut proc: Box<dyn PluginProcessor> = match self.backend() {
            // no worker and no explicit in-process choice: refused, never loaded inside the application
            Backend::Unavailable { reason } => {
                return Err(Refusal {
                    text: reason,
                    ends_render: true,
                })
            }
            Backend::OutOfProcess { worker } => {
                let mut s = RemoteSettings::new(
                    worker,
                    class.bundle.clone(),
                    cid,
                    rate,
                    CHUNK_FRAMES as u32,
                )
                .with_sidechain(want_key);
                if let Some(r) = render {
                    s = s.for_render(r.block_timeout, r.cancel.clone());
                }
                match RemoteProcessor::start(s, &class.name, class.is_instrument) {
                    Ok(p) => Box::new(p),
                    Err(StartError::Refused(e)) => return Err(e.into()),
                    Err(StartError::Plugin(e)) => {
                        // recorded, so that not every edit of the project starts it again
                        self.record_crash(&class.bundle, &class.name, "being loaded", &e);
                        return Err(Refusal {
                            text: format!("{}: {e}", class.name),
                            ends_render: true,
                        });
                    }
                    Err(e @ (StartError::Worker(_) | StartError::Cancelled)) => {
                        return Err(Refusal {
                            text: e.to_string(),
                            ends_render: true,
                        })
                    }
                }
            }
            Backend::InProcess if format == Format::Vst3 => {
                let module = self.module_for(&class.bundle)?;
                Box::new(LocalProcessor::create_keyed(
                    &module,
                    &cid,
                    &class.name,
                    class.is_instrument,
                    &settings,
                    want_key,
                )?)
            }
            Backend::InProcess => Box::new(LocalProcessor::open(
                &class.bundle,
                &cid,
                &class.name,
                class.is_instrument,
                &settings,
                want_key,
            )?),
        };
        // state: an explicit override (parked / live copy) wins over the project's
        let saved = match state_override {
            Some(s) => Some(s),
            None => match pref.read_state() {
                yamaar_plugin_host::project_ref::StateRead::None => None,
                yamaar_plugin_host::project_ref::StateRead::Ours(s) => Some(s),
                yamaar_plugin_host::project_ref::StateRead::Foreign => {
                    warnings.push(format!(
                        "track {} effect {}: the saved settings were not made by this host (foreign data); {} starts with its default settings and the saved data stays in the project",
                        key.0, key.1, class.name
                    ));
                    None
                }
                yamaar_plugin_host::project_ref::StateRead::Damaged(e) => {
                    warnings.push(format!(
                        "track {} effect {}: the saved settings are damaged ({e:?}); {} starts with its default settings and the saved data stays in the project",
                        key.0, key.1, class.name
                    ));
                    None
                }
            },
        };
        if let Some(s) = saved {
            if let Err(e) = proc.load_state(&s) {
                if let Some(why) = proc.lost() {
                    self.record_crash(&class.bundle, &class.name, "being given its settings", &why);
                    return Err(Refusal {
                        text: format!("{}: {why} while it was given its settings", class.name),
                        ends_render: true,
                    });
                }
                warnings.push(format!(
                    "track {} effect {}: {} did not accept its saved settings ({e}); it may be using partly default settings",
                    key.0, key.1, class.name
                ));
            }
        }
        // latency may depend on the restored settings
        let _ = proc.refresh_latency();
        let info = EntryInfo {
            class_id: cid,
            name: class.name.clone(),
            identifier: pref.identifier.clone(),
            manufacturer: class.vendor.clone(),
            instrument: class.is_instrument,
            bundle: class.bundle.clone(),
            sample_rate: rate,
            offline,
            key_requested: want_key,
            key_channels: proc.key_channels(),
            key_capable: proc.key_capable(),
        };
        let mut entry = PluginEntry::new(key, info, proc);
        entry.loaded = loaded;
        entry.generation = self.generation.load(Ordering::SeqCst);
        Ok((entry, warnings))
    }

    /// The bundle becomes a suspect in the scan list and the user is told.
    fn record_crash(&self, bundle: &Path, name: &str, doing: &str, why: &str) {
        self.with_catalog(|c| c.mark_crashed(bundle, &format!("{name} was {doing}: {why}")));
    }

    /// Counts a live instance in the scan list's `in use` mark / takes it out again (once each, whatever is called twice).
    fn mark(&self, e: &PluginEntry) {
        if !e.info.offline && !e.marked.swap(true, Ordering::SeqCst) {
            self.with_catalog(|c| c.mark_in_use(&e.info.bundle));
        }
    }
    fn unmark(&self, e: &PluginEntry) {
        if e.marked.swap(false, Ordering::SeqCst) {
            self.with_catalog(|c| c.release(&e.info.bundle));
        }
    }

    /// The open project was replaced by another one. Track and effect ids say nothing across projects, so no instance (and no
    /// kept setting) of the old project may turn up in the new one: the next build makes new instances from the new
    /// project's own settings, and the old ones end with the renderer that still plays them.
    pub fn new_project(&self) {
        self.stop_probes(false);
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.parked
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .clear();
    }

    /// Takes the instance out of an entry, destroys it on this (control) thread and releases its scan-list mark.
    fn dispose(&self, e: &Arc<PluginEntry>) {
        drop(e.take_processor());
        self.unmark(e);
    }

    /// Lets an instance the project no longer uses ring out. It is released at once when no renderer holds it, and
    /// otherwise by [`reap`](Self::reap): when the audio side says its tail is over, when the last renderer that holds it
    /// is gone, or after [`RETIRE_LIMIT`] (the engine stops running a tail well before that).
    fn retire(&self, e: Arc<PluginEntry>) {
        e.status.tail_done.store(false, Ordering::Relaxed);
        if Arc::strong_count(&e) == 1 {
            self.dispose(&e);
            return;
        }
        e.with_control(|p| p.close_editor());
        // no longer part of the project: its bundle is not "in use" for what it still plays out
        self.unmark(&e);
        let oldest = {
            let mut list = self.retiring.lock().unwrap_or_else(|x| x.into_inner());
            list.push((e, Instant::now()));
            (list.len() > MOST_RETIRING).then(|| list.remove(0))
        };
        if let Some((e, _)) = oldest {
            self.dispose(&e);
        }
    }

    fn reap(&self) {
        let over: Vec<Arc<PluginEntry>> = {
            let mut list = self.retiring.lock().unwrap_or_else(|x| x.into_inner());
            let mut over = Vec::new();
            list.retain(|(e, since)| {
                let goes = Arc::strong_count(e) == 1
                    || e.status.tail_done.load(Ordering::Relaxed)
                    || since.elapsed() > RETIRE_LIMIT;
                if goes {
                    over.push(Arc::clone(e));
                }
                !goes
            });
            over
        };
        for e in over {
            self.dispose(&e);
        }
    }

    /// Instances taken out of the project that have not been released yet (their tails are being played out).
    pub fn retiring_instances(&self) -> usize {
        self.retiring
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .len()
    }

    /// An instance that is still ringing and is wanted again (an undo) is taken back as it is.
    fn revive(
        &self,
        key: Key,
        cid: Option<Tuid>,
        rate: u32,
        want_key: bool,
    ) -> Option<Arc<PluginEntry>> {
        let generation = self.generation.load(Ordering::SeqCst);
        let mut list = self.retiring.lock().unwrap_or_else(|x| x.into_inner());
        let i = list.iter().position(|(e, _)| {
            e.key == key
                && Some(e.info.class_id) == cid
                && e.generation == generation
                && e.info.sample_rate == rate
                && e.info.key_requested == want_key
                && !e.replace.load(Ordering::SeqCst)
                && e.is_installed()
        })?;
        let e = list.remove(i).0;
        drop(list);
        e.clear_if_due();
        self.mark(&e);
        Some(e)
    }

    /// The settings of an instance about to go: read from it, or, when it is out of order, the last ones known.
    fn settings_of(&self, e: &PluginEntry) -> Option<PluginState> {
        let read = (!e.is_faulted())
            .then(|| e.with_control(|p| p.save_state()))
            .flatten()
            .and_then(|r| r.ok());
        read.or_else(|| {
            e.with_control(|p| p.last_known_state())
                .flatten()
                .map(|(s, _)| s)
        })
    }

    fn park(&self, e: &Arc<PluginEntry>) {
        if e.generation != self.generation.load(Ordering::SeqCst) {
            return;
        }
        if let Some(s) = self.settings_of(e) {
            self.parked
                .lock()
                .unwrap_or_else(|x| x.into_inner())
                .insert(e.key, (e.info.class_id, s));
        }
    }

    /// Live creation / reuse for one effect.
    fn live_create(
        &self,
        req: &HostedRequest,
        warnings: &mut Vec<String>,
    ) -> Result<Box<dyn HostedFx>, String> {
        let key: Key = (req.track_id, req.effect.id);
        let cur = self.epoch.load(Ordering::SeqCst);
        let cid = HostedPluginRef::read(&req.effect.raw).and_then(|r| r.class_id());
        let existing = self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .cloned();
        let mut override_state = None;
        // what changed after that state, when the old instance could not be asked
        let mut newer: Vec<(u32, f64)> = Vec::new();
        // an instance that goes on playing in the old renderer until the new one takes over
        let mut outgoing: Option<Arc<PluginEntry>> = None;
        // a second instance for a new order of the chain
        let mut renewing = false;
        let want_key = req.effect.sidechain_source().is_some();
        if existing.is_none() {
            if let Some(e) = self.revive(key, cid, req.sample_rate, want_key) {
                e.epoch.store(cur, Ordering::SeqCst);
                self.parked
                    .lock()
                    .unwrap_or_else(|x| x.into_inner())
                    .remove(&key);
                self.entries
                    .lock()
                    .unwrap_or_else(|x| x.into_inner())
                    .insert(key, Arc::clone(&e));
                return Ok(Box::new(HostedEffect::new(e)));
            }
        }
        if let Some(e) = existing {
            let ours = e.generation == self.generation.load(Ordering::SeqCst);
            if ours && Some(e.info.class_id) == cid && e.is_installed() {
                let renew = e.renew.swap(false, Ordering::SeqCst);
                renewing = renew;
                let replace = renew || e.replace.load(Ordering::SeqCst);
                if e.info.sample_rate == req.sample_rate
                    && e.info.key_requested == want_key
                    && !replace
                {
                    e.epoch.store(cur, Ordering::SeqCst);
                    return Ok(Box::new(HostedEffect::new(e)));
                }
                // the instance is prepared for one rate and one bus layout, and has one version of the plug-in loaded:
                // it is made again from its own settings
                override_state = self.settings_of(&e);
                newer = e.with_control(|p| p.unsaved_values()).unwrap_or_default();
                let why = if renew {
                    "its place in the chain changes".to_string()
                } else if replace {
                    "the plug-in was checked again".to_string()
                } else if e.info.sample_rate != req.sample_rate {
                    format!("sample rate changed to {} Hz", req.sample_rate)
                } else {
                    "the side-chain input was switched".to_string()
                };
                self.say(
                    Level::Info,
                    Some(key),
                    format!(
                        "{}: {why}; the instance is recreated with its current settings",
                        e.info.name
                    ),
                );
                if replace {
                    outgoing = Some(e);
                } else {
                    self.forget(key);
                    self.retire(e);
                }
            } else {
                self.forget(key);
                if ours {
                    self.dispose(&e);
                    if Some(e.info.class_id) != cid {
                        self.parked
                            .lock()
                            .unwrap_or_else(|x| x.into_inner())
                            .remove(&key);
                    }
                } else {
                    // another project's: it ends with the renderer that still uses it
                    self.unmark(&e);
                }
            }
        }
        if override_state.is_none() {
            if let Some((pc, s)) = self
                .parked
                .lock()
                .unwrap_or_else(|x| x.into_inner())
                .remove(&key)
            {
                if Some(pc) == cid {
                    override_state = Some(s);
                }
            }
        }
        let editor = outgoing
            .as_ref()
            .is_some_and(|o| o.with_control(|p| p.editor_open()).unwrap_or(false));
        let measure_with = renewing.then(|| override_state.clone()).flatten();
        let made = self.instantiate(key, req.effect, req.sample_rate, None, override_state);
        let mut beside = std::sync::Weak::new();
        let (entry, w) = match (made, outgoing) {
            (Ok(x), out) => {
                if let Some(old) = out {
                    if renewing {
                        beside = Arc::downgrade(&old);
                    }
                    old.with_control(|p| p.close_editor());
                    self.unmark(&old); // it ends with the renderer that still uses it
                }
                x
            }
            // nothing better came of it: what runs goes on running
            (Err(e), Some(old)) if !old.is_faulted() => {
                old.replace.store(false, Ordering::SeqCst);
                old.epoch.store(cur, Ordering::SeqCst);
                if renewing {
                    self.say(
                        Level::Error,
                        Some(key),
                        format!("{}: a second copy could not be made ({}); the change of order may be heard", old.info.name, e.text),
                    );
                }
                warnings.push(format!(
                    "{}: a new instance could not be made ({}); the one that is running is kept",
                    old.info.name, e.text
                ));
                return Ok(Box::new(HostedEffect::new(old)));
            }
            (Err(e), Some(old)) => {
                // still out of order; its settings stay with it
                old.replace.store(false, Ordering::SeqCst);
                old.epoch.store(cur, Ordering::SeqCst);
                self.say(
                    Level::Error,
                    Some(key),
                    format!("{} could not be started again: {}", old.info.name, e.text),
                );
                return Ok(Box::new(HostedEffect::new(old)));
            }
            (Err(e), None) => return Err(e.text),
        };
        warnings.extend(w);
        entry.epoch.store(cur, Ordering::SeqCst);
        *entry.heard.lock().unwrap_or_else(|x| x.into_inner()) = beside;
        self.mark(&entry);
        for (id, v) in newer {
            entry.handle.set_normalized(id, v);
        }
        let entry = Arc::new(entry);
        // (only where a second instance was in fact made; values not yet in the saved state are not measured)
        if let Some(state) =
            measure_with.filter(|_| entry.heard.lock().is_ok_and(|h| h.strong_count() > 0))
        {
            self.probes
                .lock()
                .unwrap_or_else(|x| x.into_inner())
                .wanted
                .push(probe::Request {
                    entry: Arc::downgrade(&entry),
                    key,
                    effect: req.effect.clone(),
                    rate: req.sample_rate,
                    bpm: 0.0,
                    state,
                });
        }
        // the window the user had open goes to the instance that now takes the settings
        if editor {
            let title = entry.info.name.clone();
            if let Some(Err(why)) = entry.with_control(|p| p.open_editor(&title)) {
                self.say(
                    Level::Warning,
                    Some(key),
                    format!("{title}: the plug-in window could not be opened again ({why})"),
                );
            }
        }
        self.entries
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .insert(key, Arc::clone(&entry));
        Ok(Box::new(HostedEffect::new(entry)))
    }

    fn forget(&self, key: Key) {
        self.entries
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .remove(&key);
    }

    fn offline_create(
        &self,
        req: &HostedRequest,
        how: OfflineState,
        limits: &RenderLimits,
        warnings: &mut Vec<String>,
    ) -> Result<Arc<PluginEntry>, Refusal> {
        let key: Key = (req.track_id, req.effect.id);
        let cid = HostedPluginRef::read(&req.effect.raw).and_then(|r| r.class_id());
        let mut st = None;
        if how == OfflineState::FromLive {
            let gen = self.generation.load(Ordering::SeqCst);
            st = self
                .entry(key)
                .filter(|e| Some(e.info.class_id) == cid && e.generation == gen)
                .and_then(|e| self.settings_of(&e));
            if st.is_none() {
                st = self
                    .parked
                    .lock()
                    .unwrap_or_else(|x| x.into_inner())
                    .get(&key)
                    .filter(|(pc, _)| Some(*pc) == cid)
                    .map(|(_, s)| s.clone());
            }
        }
        let (entry, w) = self.instantiate(key, req.effect, req.sample_rate, Some(limits), st)?;
        warnings.extend(w);
        Ok(Arc::new(entry))
    }

    /// Call before building a live renderer; instances not asked for between this and [`finish_build`](Self::finish_build)
    /// are parked (their state kept) and destroyed on the calling thread.
    pub fn begin_build(&self) {
        self.reap();
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.refused
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .clear();
    }

    pub fn finish_build(&self) {
        let cur = self.epoch.load(Ordering::SeqCst);
        let stale: Vec<Arc<PluginEntry>> = {
            let mut m = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            let keys: Vec<Key> = m
                .iter()
                .filter(|(_, e)| e.epoch.load(Ordering::SeqCst) != cur)
                .map(|(k, _)| *k)
                .collect();
            keys.iter().filter_map(|k| m.remove(k)).collect()
        };
        for e in stale {
            self.park(&e);
            self.say(
                Level::Info,
                Some(e.key),
                format!(
                    "{}: no longer used by the project; the instance is released once nothing of it is heard (its settings are kept)",
                    e.info.name
                ),
            );
            self.retire(e);
        }
    }

    /// The chain position of these effects is about to change while the song plays: the next
    /// [`live_renderer`](Self::live_renderer) makes a new instance of each with the settings of the running one, which goes
    /// on in the renderer that is heard until the new one has warmed. Instruments are left alone, and so is one whose
    /// settings cannot be read now (a second copy would not sound like it). Returns how many could not be marked.
    pub fn renew(&self, keys: &[Key]) -> usize {
        let mut refused = 0;
        for &key in keys {
            let Some(e) = self.entry(key) else { continue };
            if e.info.instrument {
                continue;
            }
            if e.is_faulted() || self.settings_of(&e).is_none() {
                refused += 1;
                self.say(
                    Level::Error,
                    Some(key),
                    format!("{}: its settings cannot be read, so no second copy is prepared; the change of order may be heard", e.info.name),
                );
                continue;
            }
            e.renew.store(true, Ordering::SeqCst);
        }
        refused
    }

    /// Builds the renderer for live playback with the project's plug-ins (reusing live instances).
    pub fn live_renderer(
        self: &Arc<Self>,
        project: &Project,
        sources: &dyn yamaar_engine::SourceProvider,
        settings: &yamaar_engine::RenderSettings,
    ) -> yamaar_engine::Renderer<'static> {
        self.begin_build();
        let p = LiveProvider::new(Arc::clone(self));
        let r = yamaar_engine::Renderer::new_shared_with(project, sources, settings, Some(&p));
        self.finish_build();
        self.start_probes(project.settings.bpm);
        r
    }

    /// Measures, on a thread of its own, the second instances the last build made. Until an answer is there the engine
    /// goes by its fixed time.
    fn start_probes(self: &Arc<Self>, bpm: f64) {
        // (in this process a plug-in is made and run on the control and audio threads only)
        let workers = matches!(self.backend(), Backend::OutOfProcess { .. });
        let mut probes = self.probes.lock().unwrap_or_else(|x| x.into_inner());
        probes.threads.retain(|t| !t.is_finished());
        let mut left = Vec::new();
        for mut r in std::mem::take(&mut probes.wanted)
            .into_iter()
            .filter(|_| workers)
        {
            r.bpm = bpm;
            match probes.known.get(&probe::Name::of(&r, r.bpm)) {
                Some(&m) => {
                    if let Some(e) = r.entry.upgrade() {
                        e.status.memory.set(m);
                    }
                }
                None => left.push(r),
            }
        }
        probes.queue.extend(left);
        // (one thread measures one after another; it takes what is added while it runs)
        if probes.queue.is_empty() || probes.measuring {
            return;
        }
        let (reg, stop) = (Arc::clone(self), Arc::clone(&probes.stop));
        // (no thread: nothing is measured, and the fixed time applies)
        let spawned = std::thread::Builder::new()
            .name("yamaar-plugin-probe".into())
            .spawn(move || loop {
                let r = {
                    let mut probes = reg.probes.lock().unwrap_or_else(|x| x.into_inner());
                    // (a stop has put another flag in place: what is queued now is for another thread)
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    match probes.queue.pop_front() {
                        Some(r) => r,
                        None => {
                            probes.measuring = false;
                            return;
                        }
                    }
                };
                if r.entry.strong_count() == 0 {
                    continue;
                }
                let name = probe::Name::of(&r, r.bpm);
                let found = reg
                    .probes
                    .lock()
                    .unwrap_or_else(|x| x.into_inner())
                    .known
                    .get(&name)
                    .copied();
                let Some(m) = found.or_else(|| probe::run(&reg, &r, r.bpm, &stop)) else {
                    continue;
                };
                if let Some(e) = r.entry.upgrade() {
                    e.status.memory.set(m);
                }
                let mut probes = reg.probes.lock().unwrap_or_else(|x| x.into_inner());
                if probes.known.len() >= MOST_KNOWN {
                    probes.known.clear();
                }
                probes.known.insert(name, m);
            });
        if let Ok(t) = spawned {
            probes.measuring = true;
            probes.threads.push(t);
        }
    }

    /// An instance that is only measured: never part of the project's sound.
    pub(crate) fn probe_instance(
        &self,
        key: Key,
        effect: &Effect,
        rate: u32,
        state: PluginState,
        stop: &Arc<AtomicBool>,
    ) -> Option<Arc<PluginEntry>> {
        let stop = Arc::clone(stop);
        let limits = RenderLimits {
            block_timeout: Duration::from_secs(5),
            cancel: Some(Arc::new(move || stop.load(Ordering::Relaxed))),
        };
        let (entry, _) = self
            .instantiate(key, effect, rate, Some(&limits), Some(state))
            .ok()?;
        Some(Arc::new(entry))
    }

    /// How long the instance of `key` remembers its input, where that was measured (second instances of a new order).
    pub fn measured(&self, key: Key) -> Option<Memory> {
        self.entry(key)?.status.memory.get()
    }

    /// Whether, since this was last asked, a second instance for a new order failed and the running one was kept.
    pub fn take_fell_back(&self) -> bool {
        self.fell_back.swap(false, Ordering::Relaxed)
    }

    /// Whether a measurement is still running (for tests and the status line).
    pub fn probing(&self) -> bool {
        self.probes
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .threads
            .iter()
            .any(|t| !t.is_finished())
    }

    /// Ends the measurements; with `wait`, comes back once their thread has ended.
    fn stop_probes(&self, wait: bool) {
        let (threads, stop) = {
            let mut probes = self.probes.lock().unwrap_or_else(|x| x.into_inner());
            probes.wanted.clear();
            probes.queue.clear();
            probes.measuring = false;
            let stop = std::mem::take(&mut probes.stop);
            (std::mem::take(&mut probes.threads), stop)
        };
        stop.store(true, Ordering::Relaxed);
        for t in threads.into_iter().filter(|_| wait) {
            // (the measuring thread itself can be the last to let go of the registry)
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }

    pub fn live_provider(self: &Arc<Self>) -> LiveProvider {
        LiveProvider::new(Arc::clone(self))
    }

    pub fn offline_provider(self: &Arc<Self>, how: OfflineState) -> OfflineProvider {
        OfflineProvider {
            reg: Arc::clone(self),
            how,
            limits: RenderLimits::default(),
            made: Mutex::new(Vec::new()),
            failed: Mutex::new(None),
            warnings: Mutex::new(Vec::new()),
        }
    }

    // ----- control-thread API (no UI needed) -----

    pub fn keys(&self) -> Vec<Key> {
        let mut v: Vec<Key> = self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .copied()
            .collect();
        v.sort_unstable();
        v
    }

    fn entry(&self, key: Key) -> Option<Arc<PluginEntry>> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .cloned()
    }

    pub fn parameters(&self, key: Key) -> Option<Vec<ParameterDesc>> {
        self.entry(key).map(|e| e.params.clone())
    }

    /// True when a setting of a loaded plug-in changed since the project was last given its state.
    pub fn has_unsaved_settings(&self) -> bool {
        self.live_entries()
            .iter()
            .any(|e| e.touched.load(Ordering::Relaxed))
    }

    fn live_entries(&self) -> Vec<Arc<PluginEntry>> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect()
    }

    /// Posts a normalised value (lock-free; the audio thread applies it at the start of its next block).
    pub fn set_parameter(&self, key: Key, id: u32, value: f64) -> Result<(), String> {
        let e = self
            .entry(key)
            .ok_or_else(|| format!("no plug-in instance for track {} effect {}", key.0, key.1))?;
        if value.is_nan() {
            return Err("the value is not a number".into());
        }
        if e.handle.set_normalized(id, value) {
            // the instance that is still heard while this one warms takes it too
            set_heard(&e, id, value);
            forget_memory(&e, id);
            e.touched.store(true, Ordering::Relaxed);
            e.status
                .latency_watch
                .store(WATCH_PASSES, Ordering::Relaxed);
            Ok(())
        } else {
            Err(format!("no parameter {id}"))
        }
    }

    /// The controller's value (control thread; in-process it briefly holds the instance, so one block may pass dry).
    pub fn parameter_value(&self, key: Key, id: u32) -> Option<f64> {
        self.entry(key)?
            .with_control(|p| p.get_normalized(id))
            .flatten()
    }

    /// The plug-in's own text for `normalized` of parameter `id` ("-6 dB", a program's name). `None` when the plug-in gives
    /// none or is not loaded: nothing is made up. Control thread; holds the instance for a moment.
    pub fn parameter_text(&self, key: Key, id: u32, normalized: f64) -> Option<String> {
        self.entry(key)?
            .with_control(|p| p.value_text(id, normalized.clamp(0.0, 1.0)))
            .flatten()
    }

    /// Control thread: tells the plug-in's edit controller a value that `set_parameter` posted, so its own editor shows it
    /// and `parameter_value` returns it. Holds the instance for a moment (one audio block may pass dry), so callers do it
    /// once a gesture is over, not for every step of a drag.
    pub fn sync_parameter(&self, key: Key, id: u32, value: f64) -> Result<(), String> {
        self.entry(key)
            .ok_or_else(|| format!("no plug-in instance for track {} effect {}", key.0, key.1))?
            .with_control(|p| p.sync_controller(id, value.clamp(0.0, 1.0)))
            .unwrap_or_else(|| Err("the plug-in is not loaded".into()))
    }

    /// What is known about the plug-ins of the project, for [`yamaar_model::reorder`]. Control thread; asks nothing of the
    /// plug-ins and does not hold the audio off.
    pub fn traits(&self) -> Vec<(Key, PluginTraits)> {
        self.live_entries()
            .iter()
            .map(|e| {
                // (in frames at 48 kHz, so that a length in time is judged the same at every rate)
                let tail = u64::from(e.status.tail.load(Ordering::Relaxed));
                let at_48k = tail * 48_000 / u64::from(e.info.sample_rate.max(1));
                let t = PluginTraits {
                    tail_frames: u32::try_from(at_48k).unwrap_or(u32::MAX),
                };
                (e.key, t)
            })
            .collect()
    }

    pub fn latency(&self, key: Key) -> Option<u32> {
        self.entry(key)
            .map(|e| e.status.latency.load(Ordering::Relaxed))
    }

    pub fn report(&self, key: Key) -> Option<EntryReport> {
        let e = self.entry(key)?;
        let s = &e.status;
        Some(EntryReport {
            name: e.info.name.clone(),
            instrument: e.info.instrument,
            latency: s.latency.load(Ordering::Relaxed),
            key_channels: e.info.key_channels,
            key_capable: e.info.key_capable,
            blocks: s.blocks.load(Ordering::Relaxed),
            busy_skips: s.busy_skips.load(Ordering::Relaxed),
            errors: s.errors.load(Ordering::Relaxed),
            dropped_events: s.dropped_events.load(Ordering::Relaxed),
            unmapped_events: s.unmapped_events.load(Ordering::Relaxed),
            faulted: e.is_faulted(),
            installed: e.is_installed(),
            parameter_flushes: e.with_control(|p| p.parameter_flushes()).unwrap_or(0),
            isolation: e.with_control(|p| p.isolation()).unwrap_or("removed"),
            backend: e.with_control(|p| p.backend_stats()).flatten(),
        })
    }

    /// Why the plug-in of effect `key` does not process now ("" = nothing wrong or not loaded yet but loadable):
    /// the scan list gate (missing, disabled, failed validation), a fault, or removal from the signal path.
    pub fn problem(&self, key: Key, uid: &str) -> String {
        if let Some(rep) = self.report(key) {
            return if rep.faulted {
                // the worker's end says more than "errors"
                match self
                    .entry(key)
                    .and_then(|e| e.with_control(|p| p.lost()).flatten())
                {
                    Some(why) => format!("stopped: {why} (reactivate it)"),
                    None => "stopped after errors (reactivate it)".into(),
                }
            } else if !rep.installed {
                "not in the signal path".into()
            } else {
                String::new()
            };
        }
        if let Some((_, why)) = self
            .refused
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .get(&key)
        {
            return why.clone();
        }
        match self
            .catalog
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .check(uid)
        {
            Err(e) => e,
            // the gate is happy but nothing can be loaded: the strips and the Device tab say why, not only the terminal
            Ok(_) => self
                .backend()
                .unavailable_reason()
                .unwrap_or_default()
                .to_string(),
        }
    }

    /// What is wrong with the plug-ins of the open project right now, one line each. Nothing that was put right stays in it.
    pub fn current_problems(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for e in self.live_entries() {
            if e.is_faulted() {
                let why = e.with_control(|p| p.lost()).flatten();
                v.push(format!(
                    "{} (track {}) is stopped: {}. Its settings are kept; use Reactivate on the insert, or a full rescan.",
                    e.info.name,
                    e.key.0,
                    why.unwrap_or_else(|| "it kept failing".into())
                ));
            }
        }
        for (key, (name, why)) in self
            .refused
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .iter()
        {
            // one line says it for every insert when no plug-in can run at all
            v.push(match self.backend().unavailable_reason() {
                Some(r) if r == why => r.to_string(),
                _ => format!("{name} (track {}) is not loaded: {why}", key.0),
            });
        }
        v.sort();
        v.dedup();
        v
    }

    /// The loaded plug-ins (class id, bundle), each with whether that instance is running (`false`: stopped after a fault).
    pub fn loaded_classes(&self) -> Vec<(String, PathBuf, bool)> {
        self.live_entries()
            .iter()
            .map(|e| {
                (
                    yamaar_plugin_host::vst3::abi::tuid_hex(&e.info.class_id),
                    e.info.bundle.clone(),
                    !e.is_faulted(),
                )
            })
            .collect()
    }

    /// True when any plug-in instance exists (the host then has to look after them regularly).
    pub fn has_instances(&self) -> bool {
        !self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    /// Opens the plug-in's own editor window (X11). In-process the instance is held while it opens, so a block or two may pass
    /// dry; out of process the audio goes on.
    pub fn open_editor(&self, key: Key, title: &str) -> Result<(), String> {
        let e = self
            .entry(key)
            .ok_or("no plug-in instance for this insert (not loaded)")?;
        if e.is_faulted() {
            return Err("the plug-in stopped after errors; reactivate it first".into());
        }
        // already open: a second window for the same instance is never created
        if e.with_control(|p| p.editor_open()).unwrap_or(false) {
            return Ok(());
        }
        e.with_control(|p| p.open_editor(title))
            .ok_or("the instance was removed")?
    }

    pub fn close_editor(&self, key: Key) {
        if let Some(e) = self.entry(key) {
            e.with_control(|p| p.close_editor());
        }
    }

    /// True while the editor window of `key` is open.
    pub fn editor_open(&self, key: Key) -> bool {
        self.entry(key)
            .and_then(|e| e.with_control(|p| p.editor_open()))
            .unwrap_or(false)
    }

    /// True while any plug-in editor window is open.
    pub fn any_editor_open(&self) -> bool {
        self.live_entries()
            .iter()
            .any(|e| e.with_control(|p| p.editor_open()).unwrap_or(false))
    }

    /// Puts a faulted instance back into the signal path: out of process always in a **new** worker (whatever made the old one
    /// fail is not carried over), with the last known settings and the values that changed after them. An instance that is
    /// not faulted is left alone. When it does not work the instance stays out of the signal path and can be tried again.
    pub fn reactivate(&self, key: Key) -> Result<(), String> {
        let e = self.entry(key).ok_or("no such instance")?;
        if !e.is_faulted() {
            return Ok(());
        }
        e.with_control(|p| p.retire("it is being restarted"));
        e.status.consecutive_errors.store(0, Ordering::Relaxed);
        e.status.reported_fault.store(false, Ordering::Relaxed);
        e.with_processor(|p| p.restart().map(|()| p.reset()))
            .ok_or("the instance was removed")??;
        // the worker may be new: its latency is read again (the mixer is told on the next service pass)
        if let Some(Some(l)) = e.with_control(|p| p.refresh_latency()) {
            e.status.latency.store(l, Ordering::Relaxed);
            e.status
                .latency_watch
                .store(WATCH_PASSES, Ordering::Relaxed);
        }
        e.status.faulted.store(false, Ordering::Relaxed);
        // it runs again: the crash recorded in the scan list is undone, so the plug-in can be loaded again elsewhere
        self.mark(&e);
        self.with_catalog(|c| c.clear_crashed(&e.info.bundle));
        Ok(())
    }

    /// Removes one instance (park its state, destroy it on this thread). The audio side passes audio through meanwhile.
    pub fn remove(&self, key: Key) -> bool {
        let e = self
            .entries
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .remove(&key);
        match e {
            Some(e) => {
                self.park(&e);
                self.dispose(&e);
                true
            }
            None => false,
        }
    }

    /// Drops the registry's reference **without** destroying the instance: it then lives exactly as long as the renderers
    /// that still use it, and whoever releases the last reference never destroys it on their own thread (the reaper does).
    /// For tests and for handing an instance over; normal removal is [`remove`](Self::remove).
    #[doc(hidden)]
    pub fn detach(&self, key: Key) -> bool {
        let e = self
            .entries
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .remove(&key);
        if let Some(e) = &e {
            self.unmark(e);
        }
        e.is_some()
    }

    /// Loads a project effect's saved settings into the live instance now.
    pub fn reload_state(&self, key: Key, effect: &Effect) -> Result<(), String> {
        let e = self.entry(key).ok_or("no such instance")?;
        let pref = HostedPluginRef::read(&effect.raw).ok_or("no plug-in reference")?;
        match pref.read_state() {
            yamaar_plugin_host::project_ref::StateRead::Ours(s) => e
                .with_control(|p| p.load_state(&s))
                .ok_or_else(|| "the instance was removed".to_string())?,
            yamaar_plugin_host::project_ref::StateRead::None => {
                Err("the effect has no saved settings".into())
            }
            yamaar_plugin_host::project_ref::StateRead::Foreign => {
                Err("the saved settings were not made by this host".into())
            }
            yamaar_plugin_host::project_ref::StateRead::Damaged(x) => {
                Err(format!("the saved settings are damaged ({x:?})"))
            }
        }
    }

    /// The format of a listed plug-in, as the user reads it ("" when it is not listed).
    pub fn format_name(&self, uid: &str) -> &'static str {
        self.with_catalog(|c| c.check(uid).ok())
            .and_then(|c| Format::of_bundle(&c.bundle))
            .map_or("", Format::name)
    }

    /// A project effect for a catalog class (the gate is applied now, so an unusable plug-in cannot even be added).
    pub fn new_effect(&self, effect_id: i64, uid: &str) -> Result<Effect, String> {
        let class = self
            .catalog
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .check(uid)?;
        let cid = parse_uid(&class.uid).ok_or("bad class id")?;
        let mut fx = Effect::new(effect_id, EffectKind::Plugin, Vec::new());
        fx.name = class.name.clone();
        let format = Format::of_bundle(&class.bundle).ok_or("not a plug-in bundle")?;
        HostedPluginRef::of_format(
            format,
            &class.name,
            &cid,
            &class.vendor,
            class.is_instrument,
        )
        .write(&mut fx.raw);
        Ok(fx)
    }

    /// Control thread: while blocks are flowing, waits (shortly) for the audio thread to take parameter values the plug-in
    /// has not seen yet, so that saving does not have to hand them over itself - which costs the plug-in one frame of
    /// silence (`Instance::flush_parameters`). Nothing is held while waiting: the audio thread needs the instance to take
    /// them. Returns as soon as nothing is waiting, when no block was processed for a while (nothing is playing, so no
    /// block will ever take them) or when `deadline` passes; the save then hands them over itself and keeps the value.
    ///
    /// Only needed in-process: out of process a save does not hold the instance, and the worker itself lets a flowing block
    /// carry the values.
    fn settle_parameters(&self, e: &PluginEntry, deadline: std::time::Instant) {
        if e.has_control() {
            return;
        }
        use std::sync::atomic::Ordering::Relaxed;
        let step = std::time::Duration::from_millis(5);
        let mut idle = std::time::Duration::ZERO;
        let mut seen = e.status.blocks.load(Relaxed);
        while e.handle.has_pending() && std::time::Instant::now() < deadline {
            std::thread::sleep(step);
            let now = e.status.blocks.load(Relaxed);
            idle = if now == seen {
                idle + step
            } else {
                std::time::Duration::ZERO
            };
            seen = now;
            // a block would have come by now at any usable block size: nothing is playing
            if idle >= std::time::Duration::from_millis(25) {
                return;
            }
        }
    }

    /// Writes every live instance's state (and parked state of unused ones) into the project's plug-in effects. An instance
    /// that is out of order is not asked: the settings last read from it are written, and the note says so. Returns what
    /// happened, one line per problem.
    pub fn capture_state(&self, project: &mut Project) -> Vec<String> {
        let notes = self.capture(project, false);
        for n in &notes {
            self.say(Level::Warning, None, n.clone());
        }
        notes
    }

    /// [`capture_state`](Self::capture_state) for a recovery copy made while the user works: only plug-ins in which something
    /// may have changed are asked, nothing is reported, and what is written is not what the user saved - the settings still
    /// count as unsaved.
    pub fn capture_changed(&self, project: &mut Project) {
        self.capture(project, true);
    }

    fn capture(&self, project: &mut Project, recovery: bool) -> Vec<String> {
        let mut notes = Vec::new();
        // one budget for the whole save, however many plug-ins are waiting
        let deadline = std::time::Instant::now() + Duration::from_millis(60);
        let gen = self.generation.load(Ordering::SeqCst);
        let mut keep = |strip: i64, e: &mut Effect| {
            if e.kind == EffectKind::Plugin {
                self.capture_effect((strip, e.id), e, recovery, gen, deadline, &mut notes);
            }
        };
        for t in project.tracks.iter_mut() {
            t.effects.iter_mut().for_each(|e| keep(t.id, e));
        }
        // the plug-ins of a Mixer Insert, and the instruments of the Beat Station, run on strips only the engine has
        let base = yamaar_model::inserts::virtual_base(project);
        for t in project.insert_channels.iter_mut() {
            t.effects.iter_mut().for_each(|e| keep(base + t.id, e));
        }
        yamaar_model::rack_instruments::update_plugins(project, keep);
        notes
    }

    /// [`capture`](Self::capture) for one plug-in effect.
    fn capture_effect(
        &self,
        key: Key,
        e: &mut Effect,
        recovery: bool,
        gen: u64,
        deadline: std::time::Instant,
        notes: &mut Vec<String>,
    ) {
        let Some(mut pref) = HostedPluginRef::read(&e.raw) else {
            return;
        };
        let cid = pref.class_id();
        let live = self
            .entry(key)
            .filter(|x| Some(x.info.class_id) == cid && x.generation == gen);
        let state = match live {
            Some(x) => {
                let healthy = !x.is_faulted();
                // an open editor can change things no parameter tells of
                if recovery
                    && healthy
                    && !x.touched.load(Ordering::Relaxed)
                    && !x.with_control(|p| p.editor_open()).unwrap_or(false)
                {
                    // unchanged, but the project may not have what an earlier recovery copy read
                    match x.with_control(|p| p.last_known_state()).flatten() {
                        Some((s, _)) => Some(s),
                        None => return,
                    }
                } else {
                    let read = healthy.then(|| {
                        self.settle_parameters(&x, deadline);
                        // cleared first: a change made while the state is read counts as a new one
                        let was = x.touched.swap(false, Ordering::SeqCst);
                        let r = x.with_control(|p| p.save_state());
                        if recovery && was || !matches!(r, Some(Ok(_))) {
                            x.touched.store(true, Ordering::SeqCst);
                        }
                        r
                    });
                    let why = match read {
                        Some(Some(Ok(s))) => {
                            pref.set_state(&s);
                            pref.write(&mut e.raw);
                            return;
                        }
                        Some(Some(Err(err))) => err,
                        Some(None) => return, // removed meanwhile
                        None => x
                            .with_control(|p| p.lost())
                            .flatten()
                            .unwrap_or_else(|| "it stopped after errors".into()),
                    };
                    let known = x.with_control(|p| p.last_known_state()).flatten();
                    let what = match &known {
                                Some((_, true)) => "the settings last read from it are saved; changes made after that are not in them",
                                Some((_, false)) => "the settings last read from it are saved",
                                None => "the previously saved settings are kept",
                            };
                    // a stopped plug-in whose settings are all known here loses nothing
                    if healthy || !matches!(known, Some((_, false))) {
                        notes.push(format!(
                            "track {} effect {}: could not read the settings of {} ({why}); {what}",
                            key.0, key.1, x.info.name
                        ));
                    }
                    known.map(|(s, _)| s)
                }
            }
            None => self
                .parked
                .lock()
                .unwrap_or_else(|x| x.into_inner())
                .get(&key)
                .filter(|(pc, _)| Some(*pc) == cid)
                .map(|(_, s)| s.clone()),
        };
        if let Some(s) = state {
            pref.set_state(&s);
            pref.write(&mut e.raw);
        }
    }

    /// After a scan (the catalog was read again): decides what it means for the plug-ins that are loaded. Nothing is taken out
    /// of the signal path here. Instances are only **marked**; the renderer build that follows makes the new instance first,
    /// with the settings of the old one, and the old one goes on playing until the new renderer takes over.
    ///
    /// * out of order, and the plug-in passed: a new instance;
    /// * running, and the files on disk are not the ones it was loaded from: a new instance, from the new files;
    /// * running, and the plug-in did not pass this time: it is left running, and the user is told;
    /// * running and unchanged: left alone.
    pub fn after_scan(&self) -> RescanOutcome {
        let mut out = RescanOutcome::default();
        let in_process = self.backend() == Backend::InProcess;
        for e in self.live_entries() {
            let uid = yamaar_plugin_host::vst3::abi::tuid_hex(&e.info.class_id);
            let (verdict, listed) =
                self.with_catalog(|c| (c.check(&uid), c.listed_fingerprint(&e.info.bundle)));
            match verdict {
                Err(why) if !e.is_faulted() => out.notes.push(format!(
                    "{} did not pass the new check and is left running until the project is closed: {why}",
                    e.info.name
                )),
                Err(_) => {}
                Ok(_) => {
                    let changed = listed.is_some() && e.loaded.is_some() && listed != e.loaded;
                    if changed && in_process && !e.is_faulted() {
                        out.notes.push(format!(
                            "{} changed on disk; it runs inside the application, so the new version is used after a restart",
                            e.info.name
                        ));
                    } else if e.is_faulted() || changed {
                        e.replace.store(true, Ordering::SeqCst);
                        out.renewed.push(e.info.name.clone());
                    }
                }
            }
        }
        for n in &out.notes {
            self.say(Level::Warning, None, n.clone());
        }
        out
    }

    /// Control-thread housekeeping: plug-in edits, restart requests, latency changes, fault / skip reports.
    pub fn service(&self) -> ServiceReport {
        let mut rep = ServiceReport::default();
        self.reap();
        let entries = self.live_entries();
        for e in entries {
            e.clear_if_due();
            e.with_control(|p| p.pump());
            let n_edits = rep.edits.len();
            e.handle
                .poll_plugin_edits(|id, v| rep.edits.push((e.key, id, v)));
            // (made in the plug-in's own window while another instance is still the one heard)
            for &(_, id, v) in &rep.edits[n_edits..] {
                set_heard(&e, id, v);
                forget_memory(&e, id);
            }
            if rep.edits.len() > n_edits {
                e.status
                    .latency_watch
                    .store(WATCH_PASSES, Ordering::Relaxed);
            }
            let flags = e.handle.take_restart_flags();
            // what a plug-in only shows (a meter) is not a setting
            let setting = rep.edits[n_edits..]
                .iter()
                .any(|(_, id, _)| e.params.iter().any(|p| p.id == *id && !p.read_only()));
            // "my values changed" without saying which: believed while the user has the editor open; many plug-ins also say it
            // about the settings the host has just given them
            let told = flags & !(RESTART_LATENCY_CHANGED as u32) != 0
                && e.with_control(|p| p.editor_open()).unwrap_or(false);
            if setting || told {
                e.touched.store(true, Ordering::Relaxed);
                rep.touched = true;
            }
            // only this thread counts it down; an edit may set it again in between, which then wins
            let watch = &e.status.latency_watch;
            let left = watch.load(Ordering::Relaxed);
            let dirty = left > 0;
            if dirty {
                let (now, then) = (Ordering::Relaxed, Ordering::Relaxed);
                let _ = watch.compare_exchange(left, left - 1, now, then);
            }
            if dirty || flags & (RESTART_LATENCY_CHANGED as u32) != 0 {
                if let Some(t) = e.with_control(|p| p.tail_frames()) {
                    e.status.tail.store(t, Ordering::Relaxed);
                }
                if let Some(Some(l)) = e.with_control(|p| p.refresh_latency()) {
                    if e.status.latency.swap(l, Ordering::Relaxed) != l {
                        rep.rebuild_needed = true;
                        self.say(
                            Level::Info,
                            Some(e.key),
                            format!(
                                "{}: latency is now {l} frames; delay compensation is recomputed",
                                e.info.name
                            ),
                        );
                    }
                }
            }
            let other = flags
                & !(RESTART_LATENCY_CHANGED as u32)
                & (RESTART_RELOAD_COMPONENT | RESTART_IO_CHANGED) as u32;
            if other != 0 {
                rep.unsupported_restarts.push((e.key, other));
                self.say(Level::Warning, Some(e.key), format!("{} asked for a restart (flags {other:#x}) that this host does not perform; reactivate the plug-in", e.info.name));
            }
            if let Some(Some(why)) = e.with_control(|p| p.poll_health()) {
                e.status.faulted.store(true, Ordering::Relaxed);
                e.status.reported_fault.store(true, Ordering::Relaxed); // this message is the report
                self.say(Level::Error, Some(e.key), format!("{}: {why}; the plug-in is out of the signal path until it is reactivated (the application keeps running)", e.info.name));
                // the bundle brought its worker down while it was in use: recorded as a suspect, so the plug-in manager lists
                // it under Problems and Rescan All (or Reactivate) is what brings it back. Only this bundle's entry changes.
                self.unmark(&e);
                self.record_crash(
                    &e.info.bundle,
                    &e.info.name,
                    "in use when its worker went down",
                    &why,
                );
                rep.crashed.push(e.key);
            }
            if e.is_faulted() && !e.status.reported_fault.swap(true, Ordering::Relaxed) {
                self.say(Level::Error, Some(e.key), format!("{} failed repeatedly and was taken out of the signal path (audio passes through or is silent)", e.info.name));
            }
            if e.is_faulted() && self.keep_heard(&e) {
                rep.rebuild_needed = true;
            }
            let skips = e.status.busy_skips.load(Ordering::Relaxed);
            let seen = e.status.reported_skips.swap(skips, Ordering::Relaxed);
            if skips > seen {
                self.say(Level::Warning, Some(e.key), format!("{}: {} block(s) were passed through while the control side held the plug-in", e.info.name, skips - seen));
            }
        }
        rep
    }

    /// The second instance made for a new order failed before the one it stands beside was let go: that one is the
    /// project's instance again, and the new order is applied to it without a preparation. True when a rebuild is needed
    /// for that.
    fn keep_heard(&self, failed: &Arc<PluginEntry>) -> bool {
        let old = std::mem::take(&mut *failed.heard.lock().unwrap_or_else(|x| x.into_inner()));
        let Some(old) = old
            .upgrade()
            .filter(|o| !o.is_faulted() && o.is_installed() && o.generation == failed.generation)
        else {
            return false;
        };
        {
            let mut entries = self.entries.lock().unwrap_or_else(|x| x.into_inner());
            match entries.get_mut(&failed.key) {
                Some(current) if Arc::ptr_eq(current, failed) => *current = Arc::clone(&old),
                _ => return false,
            }
        }
        self.mark(&old);
        self.say(
            Level::Error,
            Some(failed.key),
            format!(
                "{}: the second copy for the new order failed; the running one is kept, and the change of order may be heard",
                old.info.name
            ),
        );
        self.retire(Arc::clone(failed));
        self.fell_back.store(true, Ordering::Relaxed);
        true
    }

    /// Releases every instance on this thread and restores the scan list marks. Also done on drop.
    pub fn shutdown(&self) {
        self.stop_probes(true);
        let mut all: Vec<Arc<PluginEntry>> = {
            let mut m = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            m.drain().map(|(_, e)| e).collect()
        };
        let mut retiring = self.retiring.lock().unwrap_or_else(|x| x.into_inner());
        all.extend(retiring.drain(..).map(|(e, _)| e));
        drop(retiring);
        for e in all {
            self.dispose(&e);
        }
    }
}

impl Drop for PluginRegistry {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Why an instance was not made.
struct Refusal {
    text: String,
    /// A render without this plug-in would not be what the user asked for, and it is not the project's or the scan list's
    /// doing: the render ends with this text. Otherwise it goes on with a warning, as it does for a plug-in that is not
    /// installed.
    ends_render: bool,
}

impl From<String> for Refusal {
    fn from(text: String) -> Refusal {
        Refusal {
            text,
            ends_render: false,
        }
    }
}

/// What [`PluginRegistry::after_scan`] decided.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RescanOutcome {
    /// Loaded plug-ins that get a new instance in the next build.
    pub renewed: Vec<String>,
    /// One line for each loaded plug-in the scan has something to say about.
    pub notes: Vec<String>,
}

/// How long a render waits for a plug-in, and who can end it.
#[derive(Clone)]
struct RenderLimits {
    block_timeout: Duration,
    cancel: Option<CancelCheck>,
}

impl Default for RenderLimits {
    fn default() -> RenderLimits {
        RenderLimits {
            block_timeout: Duration::from_secs(20),
            cancel: None,
        }
    }
}

/// Live provider: reuses persistent instances.
pub struct LiveProvider {
    reg: Arc<PluginRegistry>,
    warnings: Mutex<Vec<String>>,
}

impl LiveProvider {
    fn new(reg: Arc<PluginRegistry>) -> LiveProvider {
        LiveProvider {
            reg,
            warnings: Mutex::new(Vec::new()),
        }
    }
}

impl PluginProvider for LiveProvider {
    fn create(&self, req: &HostedRequest) -> Result<Box<dyn HostedFx>, String> {
        let mut w = Vec::new();
        let r = self.reg.live_create(req, &mut w);
        self.warnings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(w);
        if let Err(e) = &r {
            let key = (req.track_id, req.effect.id);
            self.reg.say(Level::Error, Some(key), e.clone());
            self.reg
                .refused
                .lock()
                .unwrap_or_else(|x| x.into_inner())
                .insert(key, (req.effect.name.clone(), e.clone()));
        }
        r
    }
    fn take_warnings(&self) -> Vec<String> {
        std::mem::take(&mut *self.warnings.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Offline provider: new, independent instances for every renderer built with it, each in a worker of its own. When one of
/// them ends or hangs, [`failure`](PluginProvider::failure) says so and the render stops with that text; the application goes
/// on.
pub struct OfflineProvider {
    reg: Arc<PluginRegistry>,
    how: OfflineState,
    limits: RenderLimits,
    /// The instances of the renderers that are still there.
    made: Mutex<Vec<Weak<PluginEntry>>>,
    failed: Mutex<Option<String>>,
    warnings: Mutex<Vec<String>>,
}

impl OfflineProvider {
    /// `cancelled` is asked while a render waits for a plug-in, so a plug-in that hangs does not hold up a cancel.
    pub fn with_cancel(mut self, cancelled: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        self.limits.cancel = Some(Arc::new(cancelled));
        self
    }
    /// Longest time one block may take in one plug-in (20 s unless set).
    pub fn with_block_timeout(mut self, t: Duration) -> Self {
        self.limits.block_timeout = t;
        self
    }
    fn cancelled(&self) -> bool {
        self.limits.cancel.as_ref().is_some_and(|c| c())
    }
}

impl PluginProvider for OfflineProvider {
    fn create(&self, req: &HostedRequest) -> Result<Box<dyn HostedFx>, String> {
        let mut w = Vec::new();
        let r = self.reg.offline_create(req, self.how, &self.limits, &mut w);
        self.warnings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(w);
        match r {
            Ok(e) => {
                let mut made = self.made.lock().unwrap_or_else(|e| e.into_inner());
                made.retain(|m| m.strong_count() > 0);
                made.push(Arc::downgrade(&e));
                Ok(Box::new(HostedEffect::new(e)))
            }
            Err(e) => {
                if e.ends_render && !self.cancelled() {
                    self.failed
                        .lock()
                        .unwrap_or_else(|x| x.into_inner())
                        .get_or_insert(e.text.clone());
                }
                Err(e.text)
            }
        }
    }
    fn take_warnings(&self) -> Vec<String> {
        std::mem::take(&mut *self.warnings.lock().unwrap_or_else(|e| e.into_inner()))
    }
    fn failure(&self) -> Option<String> {
        let mut failed = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        if failed.is_some() || self.cancelled() {
            return failed.clone();
        }
        let made: Vec<Arc<PluginEntry>> = self
            .made
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        for e in made {
            if let Some(why) = e.with_control(|p| p.lost()).flatten() {
                self.reg
                    .record_crash(&e.info.bundle, &e.info.name, "used for a render", &why);
                *failed = Some(format!(
                    "{} (track {}, effect {}): {why}. Rescan it in the plug-in manager before you try again.",
                    e.info.name, e.key.0, e.key.1
                ));
            } else if e.is_faulted() {
                *failed = Some(format!(
                    "{} (track {}, effect {}) kept failing or gave audio that is not a number.",
                    e.info.name, e.key.0, e.key.1
                ));
            }
            if failed.is_some() {
                break;
            }
        }
        failed.clone()
    }
}
