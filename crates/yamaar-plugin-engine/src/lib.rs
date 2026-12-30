//! yamaar-plugin-engine — CP09d: hosted VST3 plug-ins in the mixer.
//!
//! WHAT RUNS WHERE (read this before trusting it)
//! * Scanning and validation run in a worker **process** (`yamaar-plugin-sandbox` / `-worker`).
//! * Live processing and **renders** (export, freeze, bounce) run in worker processes too, one per plug-in instance
//!   ([`remote`]). A plug-in that crashes or hangs ends its worker; the application, the other plug-ins and the project go on.
//! * In-process hosting exists for tests and for a user who sets `YAMAAR_PLUGIN_BACKEND=inprocess`. It is never chosen on the
//!   user's behalf.
//! * Crash isolation, **not** a security sandbox: a worker has the user's rights.
//!
//! CP09e (no UI so far): [`manager::PluginManager`] is the plug-in manager's back end (list, search, favourites, recent, enable,
//! folders, scan job with real progress).
//!
//! NOT here: other formats than VST3, Windows / macOS.

pub mod catalog;
pub mod effect;
pub mod entry;
pub mod manager;
mod probe;
pub mod processor;
pub mod registry;
pub mod remote;

pub use catalog::{Catalog, CatalogClass, ValidationPolicy, ValidationState};
pub use effect::HostedEffect;
pub use entry::{Key, PluginEntry};
pub use manager::{
    KindFilter, PluginManager, Query, Row, RowStatus, ScanJob, ScanProgress, ScanRequest,
};
pub use processor::{droplog, BackendStats, LocalProcessor, PluginProcessor};
pub use registry::{
    hosted_summary, parse_uid, Backend, EntryReport, HostedSummary, Level, LiveProvider, Message,
    OfflineProvider, OfflineState, PluginRegistry, RescanOutcome, ServiceReport,
};
pub use remote::{CancelCheck, RemoteHandle, RemoteProcessor, RemoteSettings, StartError};
/// The saved scan list, for callers that already depend on this crate (the application reads and writes it through here).
pub use yamaar_plugin_host::project_ref::HostedPluginRef;
pub use yamaar_plugin_host::state::PluginState;
pub use yamaar_plugin_sandbox::store;

/// The audio / scan worker program (`YAMAAR_PLUGIN_WORKER`, or next to the running program), if it can be found.
pub fn locate_worker() -> Option<std::path::PathBuf> {
    yamaar_plugin_sandbox::client::locate_worker()
}

/// What the user is told when no worker program was found: what is wrong, what it means, and the two ways out.
pub const MISSING_WORKER: &str = "yamaar-plugin-worker was not found next to the program, so no plug-in can be loaded. Build it (cargo build --release -p yamaar-app -p yamaar-plugin-worker) or set YAMAAR_PLUGIN_WORKER to its path. Plug-ins are not run inside the application, because a crash in one would end it.";

/// The worker to run plug-ins with, or a sentence for the user: none found, `YAMAAR_PLUGIN_WORKER` points at something wrong, or
/// the worker is from another build. Starts the worker once, without a plug-in, to be sure.
pub fn find_worker() -> Result<std::path::PathBuf, String> {
    use yamaar_core::plugin_formats::{loads_nothing, Os};
    if let Some(why) = loads_nothing(Os::current()) {
        return Err(format!("No plug-in can be used: {why}.")); // whatever the worker is: building another would not help
    }
    let w = locate_worker().ok_or_else(|| MISSING_WORKER.to_string())?;
    yamaar_plugin_sandbox::client::check_worker(&w)?;
    Ok(w)
}

/// The decision [`choose_backend`] makes, with the two things it depends on given instead of read from the environment.
/// In-process hosting happens only when the user asked for it: without a usable worker the answer is
/// [`Backend::Unavailable`], never `InProcess`.
pub fn backend_for(
    worker: Result<std::path::PathBuf, String>,
    user_asked_inprocess: bool,
) -> Backend {
    match (user_asked_inprocess, worker) {
        (true, _) => Backend::InProcess,
        (false, Ok(worker)) => Backend::OutOfProcess { worker },
        (false, Err(reason)) => Backend::Unavailable { reason },
    }
}

/// The user asked for plug-ins inside the application (`YAMAAR_PLUGIN_BACKEND=inprocess`).
pub fn wants_in_process() -> bool {
    std::env::var("YAMAAR_PLUGIN_BACKEND").ok().as_deref() == Some("inprocess")
}

/// The formats sentence of the plug-in manager, from the host's own table ([`yamaar_core::plugin_formats`]).
pub fn formats_text() -> String {
    yamaar_core::plugin_formats::summary(yamaar_core::plugin_formats::Os::current())
}

/// Where the application runs plug-ins, for playback and for renders. `YAMAAR_PLUGIN_BACKEND=inprocess` forces the in-process
/// backend (an explicit choice of the user); otherwise worker processes are used. When there is no usable worker
/// ([`find_worker`]) plug-ins are not loaded at all ([`Backend::Unavailable`]) and an error is issued (see
/// [`PluginRegistry::take_messages`], and [`PluginRegistry::problem`] per insert): hosting third-party code inside the
/// application is never chosen on the user's behalf, because a crash in the plug-in would then end the program. A worker that
/// cannot start for one plug-in is an error for that plug-in; it never turns into in-process processing either.
pub fn choose_backend(reg: &PluginRegistry) -> Backend {
    let b = if wants_in_process() {
        Backend::InProcess
    } else {
        backend_for(find_worker(), false)
    };
    if let Some(why) = b.unavailable_reason() {
        reg.error(why.to_string());
    }
    reg.set_backend(b.clone());
    b
}

#[cfg(test)]
mod backend_choice_tests {
    use super::*;

    #[test]
    fn without_a_worker_plugins_are_refused_rather_than_run_inside_the_application() {
        let b = backend_for(Err(MISSING_WORKER.into()), false);
        let why = b
            .unavailable_reason()
            .unwrap_or_else(|| panic!("a missing worker must not give {b:?}"));
        // the user is told what is wrong, both ways out, and why plug-ins are not simply run here
        assert!(why.contains("yamaar-plugin-worker"), "{why}");
        assert!(why.contains("cargo build --release"), "{why}");
        assert!(why.contains("YAMAAR_PLUGIN_WORKER"), "{why}");
        assert!(why.contains("not run inside the application"), "{why}");
        assert_ne!(b, Backend::InProcess);
    }

    #[test]
    fn in_process_hosting_happens_only_when_the_user_asks_for_it() {
        assert_eq!(
            backend_for(Err(MISSING_WORKER.into()), true),
            Backend::InProcess
        );
        let w = std::path::PathBuf::from("/nowhere/yamaar-plugin-worker");
        assert_eq!(
            backend_for(Ok(w.clone()), false),
            Backend::OutOfProcess { worker: w }
        );
        // an explicit choice wins over a worker that is there
        assert_eq!(
            backend_for(Ok("/nowhere/yamaar-plugin-worker".into()), true),
            Backend::InProcess
        );
    }
}
