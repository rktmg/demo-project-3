//! CP09d glue between the application and `yamaar-plugin-engine`.
//!
//! One plug-in registry lives for the whole process (created the first time a project that uses hosted plug-ins is
//! opened), so a device change — which makes a new `EngineBridge` — does not destroy and recreate the running plug-ins and
//! lose their live settings. Projects without hosted plug-ins never touch any of this: no scan list is read, no registry
//! exists, and the engine is built exactly as before.
//!
//! Plug-ins run in worker processes (see `choose_backend`), for playback and for renders: a crash ends the worker, not the
//! application. Without a usable worker program they are not loaded; only `YAMAAR_PLUGIN_BACKEND=inprocess` runs them inside
//! this process.

use std::sync::{Arc, Mutex, OnceLock};
use yamaar_model::{EffectKind, Project};
use yamaar_plugin_engine::{Catalog, PluginRegistry, ValidationPolicy};

static REGISTRY: OnceLock<Mutex<Option<Arc<PluginRegistry>>>> = OnceLock::new();

fn cell() -> &'static Mutex<Option<Arc<PluginRegistry>>> {
    REGISTRY.get_or_init(|| Mutex::new(None))
}

/// True when any track, Mixer Insert or Beat Station channel has a hosted plug-in.
pub fn has_plugin_effects(p: &Project) -> bool {
    yamaar_model::strip::all(p).any(|t| t.effects.iter().any(|e| e.kind == EffectKind::Plugin))
        || !yamaar_model::rack_instruments::plugins(p).is_empty()
}

/// The registry, if one was created in this process.
pub fn existing() -> Option<Arc<PluginRegistry>> {
    cell().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The registry to build `p` with: the existing one, or a new one when `p` uses hosted plug-ins, else `None`.
pub fn for_project(p: &Project) -> Option<Arc<PluginRegistry>> {
    if has_plugin_effects(p) {
        return Some(ensure());
    }
    existing()
}

/// The registry, created now if this process has none yet (adding the first hosted plug-in to a project needs it).
pub fn ensure() -> Arc<PluginRegistry> {
    let mut g = cell().lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        let catalog = match crate::settings_io::config_dir() {
            Some(d) => {
                let mut c = Catalog::load(&d, ValidationPolicy::RequirePassed);
                // classes the user turned off in the plug-in manager stay off
                c.set_disabled(yamaar_plugin_engine::PluginManager::open(&d, None).disabled());
                c
            }
            None => Catalog::empty(),
        };
        let reg = PluginRegistry::new(catalog);
        yamaar_plugin_engine::choose_backend(&reg);
        *g = Some(reg);
    }
    g.clone().expect("registry was just created")
}

/// The plug-ins of a render of the open project: instances of their own with the settings the live ones have now. A cancel of
/// the render ends the wait for a plug-in that hangs.
pub fn render_provider(
    reg: &Arc<PluginRegistry>,
    control: &Arc<yamaar_engine::export::ExportControl>,
) -> yamaar_plugin_engine::OfflineProvider {
    let c = Arc::clone(control);
    reg.offline_provider(yamaar_plugin_engine::OfflineState::FromLive)
        .with_cancel(move || c.cancelled())
}

/// Another project takes the place of the open one: nothing of the old one's plug-ins may turn up in it.
pub fn project_replaced() {
    if let Some(r) = existing() {
        r.new_project();
    }
}

/// A copy of `p` with the settings its loaded plug-ins have now, for a recovery copy. `p` itself is left alone, and the
/// settings still count as unsaved. `None` when the project has no plug-in loaded.
pub fn with_live_settings(p: &Project) -> Option<Project> {
    let reg = existing().filter(|r| r.has_instances() && has_plugin_effects(p))?;
    let mut copy = p.clone();
    reg.capture_changed(&mut copy);
    Some(copy)
}

/// Releases every plug-in instance (and restores the scan list marks); call on a clean shutdown.
pub fn shutdown() {
    if let Some(r) = existing() {
        r.shutdown();
    }
}
