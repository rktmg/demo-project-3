//! The `yamaar-plugin-scan` command: scans (and optionally validates) VST3 bundles in worker processes and prints the result.
//!
//! ```text
//! yamaar-plugin-scan [--validate] [--rescan-suspects] [--force] [--no-store] [--list]
//!                    [--worker PATH] [--config-dir DIR] [--folder DIR]... [BUNDLE]...
//!                    [--hello-timeout S] [--scan-timeout S] [--validate-timeout S]
//! ```
//! Exit code: 0 all good, 1 some bundle failed, 2 usage or setup error.

use crate::client::{locate_worker, WorkerConfig};
use crate::scan::{
    default_folders, find_bundles, scan_bundles, BundleStatus, ScanOptions, Validation,
};
use crate::store::Store;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("YAMAAR_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("XDG_CONFIG_HOME").map(|d| PathBuf::from(d).join("YamAarStudio"))
        })
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join("YamAarStudio"))
        })
}

const USAGE: &str = "usage: yamaar-plugin-scan [--validate] [--rescan-suspects] [--force] [--no-store] [--list] \
[--worker PATH] [--config-dir DIR] [--folder DIR]... [--hello-timeout S] [--scan-timeout S] [--validate-timeout S] [BUNDLE]...";

fn secs(v: Option<String>, what: &str) -> Result<Duration, String> {
    let v = v.ok_or(format!("{what} needs a value"))?;
    let s: f64 = v
        .parse()
        .map_err(|_| format!("{what}: '{v}' is not a number"))?;
    if !(0.05..=3600.0).contains(&s) {
        return Err(format!(
            "{what}: {s} is out of range (0.05 .. 3600 seconds)"
        ));
    }
    Ok(Duration::from_secs_f64(s))
}

/// Runs the command; returns the exit code. Output goes to `out` (so tests can read it).
pub fn run(args: Vec<String>, out: &mut dyn std::io::Write) -> i32 {
    match run_inner(args, out) {
        Ok(code) => code,
        Err(e) => {
            let _ = writeln!(out, "error: {e}");
            2
        }
    }
}

fn run_inner(args: Vec<String>, out: &mut dyn std::io::Write) -> Result<i32, String> {
    let mut it = args.into_iter();
    let (mut validate, mut rescan, mut force, mut no_store, mut list) =
        (false, false, false, false, false);
    let (mut worker, mut cfg_dir): (Option<PathBuf>, Option<PathBuf>) = (None, None);
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut bundles: Vec<PathBuf> = Vec::new();
    let (mut hello, mut scan_t, mut val_t) = (None, None, None);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--validate" => validate = true,
            "--rescan-suspects" => rescan = true,
            "--force" => force = true,
            "--no-store" => no_store = true,
            "--list" => list = true,
            "--worker" => worker = Some(it.next().ok_or("--worker needs a path")?.into()),
            "--config-dir" => cfg_dir = Some(it.next().ok_or("--config-dir needs a path")?.into()),
            "--folder" => folders.push(it.next().ok_or("--folder needs a path")?.into()),
            "--hello-timeout" => hello = Some(secs(it.next(), &a)?),
            "--scan-timeout" => scan_t = Some(secs(it.next(), &a)?),
            "--validate-timeout" => val_t = Some(secs(it.next(), &a)?),
            "-h" | "--help" => {
                let _ = writeln!(out, "{USAGE}");
                return Ok(0);
            }
            s if s.starts_with("--") => return Err(format!("unknown option {s}\n{USAGE}")),
            _ => bundles.push(PathBuf::from(a)),
        }
    }
    let dir = cfg_dir.or_else(config_dir);

    if list {
        let dir = dir.ok_or("no configuration folder")?;
        let (store, note) = Store::load(&dir);
        if let Some(n) = note {
            let _ = writeln!(out, "note: {n}");
        }
        for e in store.entries.iter() {
            let _ = writeln!(out, "{}  [{}] {}", e.path, e.tag, e.detail);
            for c in &e.classes {
                let _ = writeln!(
                    out,
                    "    {} ({}) {}",
                    c.record.name, c.record.uid, c.validation
                );
            }
        }
        return Ok(0);
    }

    let worker = worker.or_else(locate_worker).ok_or("the worker (yamaar-plugin-worker) was not found; use --worker PATH or YAMAAR_PLUGIN_WORKER")?;
    let mut wc = WorkerConfig::new(worker);
    if let Some(d) = hello {
        wc.hello_timeout = d;
    }
    if let Some(d) = scan_t {
        wc.scan_timeout = d;
    }
    if let Some(d) = val_t {
        wc.validate_timeout = d;
    }
    let mut opts = ScanOptions::new(wc);
    opts.validate = validate;
    opts.rescan_suspects = rescan;
    opts.force = force;

    if bundles.is_empty() {
        if folders.is_empty() {
            folders = default_folders(std::env::var_os("HOME").map(PathBuf::from).as_deref());
        }
        for f in &folders {
            bundles.extend(find_bundles(f));
        }
    } else {
        // explicit bundles; folders (if any) are added
        for f in &folders {
            bundles.extend(find_bundles(f));
        }
    }
    bundles.sort();
    bundles.dedup();

    let cancel = AtomicBool::new(false);
    let mut store_holder;
    let store_arg = if no_store {
        None
    } else {
        let d = dir
            .as_ref()
            .ok_or("no configuration folder (use --config-dir or --no-store)")?;
        let (st, note) = Store::load(d);
        if let Some(n) = note {
            let _ = writeln!(out, "note: {n}");
        }
        store_holder = st;
        Some((&mut store_holder, d.as_path()))
    };
    let report = scan_bundles(&bundles, &opts, store_arg, &cancel);

    let mut bad = 0;
    for b in &report.bundles {
        let _ = writeln!(
            out,
            "{}: {}{}",
            b.path.display(),
            b.status,
            if b.cached { " (saved result)" } else { "" }
        );
        for c in &b.classes {
            let v = match &c.validation {
                Validation::NotRun => String::new(),
                Validation::PassedEarlier => "  validation: passed (earlier scan)".into(),
                Validation::Passed(r) => format!(
                    "  validated: {} blocks, peak {:.3}, state {} bytes",
                    r.blocks, r.peak, r.state_bytes
                ),
                Validation::Failed(t) => format!("  validation: {t}"),
            };
            let _ = writeln!(
                out,
                "    {} [{}]{}{v}",
                c.record.name,
                c.record.uid,
                if c.record.is_instrument {
                    " instrument"
                } else {
                    ""
                }
            );
        }
        for r in &b.refused {
            let _ = writeln!(out, "    refused: {r}");
        }
        if !b.stderr_tail.trim().is_empty() {
            let _ = writeln!(
                out,
                "    worker stderr (tail): {}",
                b.stderr_tail.trim().replace('\n', " / ")
            );
        }
        if !matches!(b.status, BundleStatus::Ok) {
            bad += 1;
        }
    }
    for p in &report.unreaped {
        let _ = writeln!(out, "WARNING: worker process {p} could not be stopped");
    }
    for e in &report.persist_errors {
        let _ = writeln!(out, "WARNING: saved list: {e}");
    }
    if let Some(a) = &report.aborted {
        let _ = writeln!(out, "scan stopped: {a}");
    }
    let _ = writeln!(
        out,
        "{} bundle(s), {} not ok, {} worker(s) started",
        report.bundles.len(),
        bad,
        report.workers_started
    );
    Ok(
        if bad > 0 || report.aborted.is_some() || !report.unreaped.is_empty() {
            1
        } else {
            0
        },
    )
}
