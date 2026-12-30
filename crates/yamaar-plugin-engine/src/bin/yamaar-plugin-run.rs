//! `yamaar-plugin-run` — the no-UI way to use hosted plug-ins (CP09d). Plug-ins run in worker processes, as in the
//! application; `YAMAAR_PLUGIN_BACKEND=inprocess` runs them in this tool instead (a plug-in that crashes then ends it).
//!
//! ```text
//! yamaar-plugin-run identify <bundle.vst3>... [--config DIR]    scan + validate in the worker, save to the scan list
//! yamaar-plugin-run list [--config DIR]                         every class, its bundle and validation state
//! yamaar-plugin-run info <class-id> [--config DIR]              create it (gate applies): latency and parameters
//! yamaar-plugin-run render <project> <out.wav> [--config DIR] [--rate N] [--tail SECONDS]
//!                                                               offline render with independent plug-in instances
//! yamaar-plugin-run manager list [--search TEXT] [--kind effect|instrument] [--favorites] [--usable] [--config DIR]
//! yamaar-plugin-run manager recent | folders [--config DIR]
//! yamaar-plugin-run manager scan [--folder DIR] [--no-validate] [--force] [--rescan-suspects] [--config DIR]
//! yamaar-plugin-run manager favorite|unfavorite|enable|disable <class-id> [--config DIR]
//! yamaar-plugin-run manager add-folder|remove-folder <dir> [--config DIR]
//! ```
//! `--config` defaults to `YAMAAR_CONFIG_DIR`, else `~/.config/YamAarStudio` (where `plugin-scan.json` lives).
//! Exit status: 0 ok, 1 failure, 2 usage.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use yamaar_engine::{render_project_with, MemorySources, RenderSettings};
use yamaar_plugin_engine::{
    choose_backend, Backend, Catalog, OfflineState, PluginRegistry, ValidationPolicy,
    ValidationState,
};
use yamaar_plugin_sandbox::client::{locate_worker, WorkerConfig};
use yamaar_plugin_sandbox::scan::{scan_bundles, ScanOptions};
use yamaar_plugin_sandbox::store::Store;

fn die(m: impl std::fmt::Display, code: i32) -> ! {
    eprintln!("yamaar-plugin-run: {m}");
    std::process::exit(code)
}

fn config_dir(opts: &HashMap<String, String>) -> PathBuf {
    if let Some(d) = opts.get("config") {
        return PathBuf::from(d);
    }
    if let Some(d) = std::env::var_os("YAMAAR_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    match std::env::var_os("HOME") {
        Some(h) => PathBuf::from(h).join(".config").join("YamAarStudio"),
        None => die("no config folder: pass --config DIR", 2),
    }
}

fn split(args: &[String]) -> (Vec<String>, HashMap<String, String>) {
    let (mut pos, mut opts) = (Vec::new(), HashMap::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if let Some(k) = a.strip_prefix("--") {
            if matches!(
                k,
                "favorites" | "usable" | "no-validate" | "force" | "rescan-suspects"
            ) {
                opts.insert(k.to_string(), String::new());
                continue;
            }
            match it.next() {
                Some(v) => {
                    opts.insert(k.to_string(), v.clone());
                }
                None => die(format!("--{k} needs a value"), 2),
            }
        } else {
            pos.push(a.clone());
        }
    }
    (pos, opts)
}

fn state_text(v: &ValidationState) -> String {
    match v {
        ValidationState::Passed => "validated".into(),
        ValidationState::NotRun => "not validated".into(),
        ValidationState::Failed(w) => format!("validation FAILED: {w}"),
    }
}

fn cmd_identify(pos: &[String], opts: &HashMap<String, String>) {
    if pos.len() < 2 {
        die("identify needs at least one bundle", 2);
    }
    let dir = config_dir(opts);
    let _ = std::fs::create_dir_all(&dir);
    let worker = locate_worker().unwrap_or_else(|| die("the scan worker (yamaar-plugin-worker) was not found next to this program; set YAMAAR_PLUGIN_WORKER", 1));
    let (mut store, note) = Store::load(&dir);
    if let Some(n) = note {
        eprintln!("note: {n}");
    }
    let mut so = ScanOptions::new(WorkerConfig::new(worker));
    so.validate = true;
    let bundles: Vec<PathBuf> = pos[1..].iter().map(PathBuf::from).collect();
    let rep = scan_bundles(
        &bundles,
        &so,
        Some((&mut store, &dir)),
        &AtomicBool::new(false),
    );
    for b in &rep.bundles {
        println!("{}: {:?}", b.path.display(), b.status);
        for c in &b.classes {
            println!(
                "  {} [{}] {} — {:?}",
                c.record.uid,
                c.record.name,
                if c.record.is_instrument {
                    "instrument"
                } else {
                    "effect"
                },
                c.validation.clone()
            );
        }
    }
    if let Some(a) = rep.aborted {
        die(a, 1);
    }
}

fn catalog(opts: &HashMap<String, String>) -> Catalog {
    let dir = config_dir(opts);
    let mut c = Catalog::load(&dir, ValidationPolicy::RequirePassed);
    c.set_disabled(yamaar_plugin_engine::PluginManager::open(&dir, None).disabled());
    c
}

fn cmd_list(opts: &HashMap<String, String>) {
    let c = catalog(opts);
    if let Some(n) = &c.load_note {
        eprintln!("note: {n}");
    }
    let classes = c.classes();
    if classes.is_empty() {
        println!("(the scan list is empty; run `identify` first)");
    }
    for k in classes {
        println!(
            "{}  {}  [{}]  {}  {}",
            k.uid,
            k.name,
            if k.is_instrument {
                "instrument"
            } else {
                "effect"
            },
            state_text(&k.validation),
            k.bundle.display()
        );
    }
    for e in c.store().suspects() {
        println!(
            "SUSPECT {} ({}: {}) — not activated until rescanned",
            e.path, e.tag, e.detail
        );
    }
}

/// The registry with the same choice of backend as the application's.
fn registry(opts: &HashMap<String, String>) -> std::sync::Arc<PluginRegistry> {
    let reg = PluginRegistry::new(catalog(opts));
    if let Some(why) = choose_backend(&reg).unavailable_reason() {
        die(why, 1);
    }
    reg
}

fn cmd_info(pos: &[String], opts: &HashMap<String, String>) {
    let Some(uid) = pos.get(1) else {
        die("info needs a class id", 2)
    };
    let reg = registry(opts);
    let fx = reg.new_effect(1, uid).unwrap_or_else(|e| die(e, 1));
    let prov = reg.offline_provider(OfflineState::FromProject);
    let req = yamaar_engine::HostedRequest {
        track_id: 0,
        effect: &fx,
        sample_rate: 48000,
        max_block: 1024,
    };
    let created = yamaar_engine::PluginProvider::create(&prov, &req);
    let h = created.unwrap_or_else(|e| die(e, 1));
    println!("{}", fx.name);
    println!(
        "  kind: {}",
        if h.is_instrument() {
            "instrument"
        } else {
            "effect"
        }
    );
    println!("  latency: {} frames", h.latency_frames());
    println!(
        "  isolation: {}",
        if reg.backend() == Backend::InProcess {
            "in-process (a crash in the plug-in ends this program)"
        } else {
            "worker process"
        }
    );
    let mut i = 0;
    while let Some(id) = h.param_id_at(i) {
        println!("  parameter {i}: id {id}");
        i += 1;
    }
}

fn cmd_render(pos: &[String], opts: &HashMap<String, String>) {
    if pos.len() < 3 {
        die("render needs <project> <out.wav>", 2);
    }
    let text =
        std::fs::read_to_string(&pos[1]).unwrap_or_else(|e| die(format!("{}: {e}", pos[1]), 1));
    let project = yamaar_project::read_project_str(&text)
        .unwrap_or_else(|e| die(format!("{}: {e}", pos[1]), 1));
    let rate: u32 = opts.get("rate").map_or(48000, |v| {
        v.parse().unwrap_or_else(|_| die("bad --rate", 2))
    });
    let tail: f64 = opts
        .get("tail")
        .map_or(2.0, |v| v.parse().unwrap_or_else(|_| die("bad --tail", 2)));
    let dir = PathBuf::from(&pos[1])
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let mut srcs = MemorySources::new();
    let sample_assets = yamaar_model::assets::sample_channel_assets(&project);
    for a in &project.assets {
        if !project.clips.iter().any(|c| c.asset_id == a.id) && !sample_assets.contains(&a.id) {
            continue;
        }
        let path = if std::path::Path::new(&a.path).is_absolute() {
            PathBuf::from(&a.path)
        } else {
            dir.join(&a.path)
        };
        match std::fs::read(&path)
            .ok()
            .and_then(|b| yamaar_media::wav::read(&b).ok())
        {
            Some(buf) => srcs.insert(&a.id, buf),
            None => eprintln!(
                "warning: asset {} ({}) could not be read as WAV; its clips are silent",
                a.id,
                path.display()
            ),
        }
    }
    let reg = registry(opts);
    let prov = reg.offline_provider(OfflineState::FromProject);
    let r = render_project_with(
        &project,
        &srcs,
        &RenderSettings {
            sample_rate: rate,
            tail_seconds: tail,
            ..Default::default()
        },
        Some(&prov),
    );
    for w in &r.warnings {
        eprintln!("warning: {w}");
    }
    for m in reg.take_messages() {
        eprintln!("plug-in: {}", m.text);
    }
    if let Some(why) = &r.failure {
        die(format!("nothing was written: a plug-in failed. {why}"), 1);
    }
    let bytes = yamaar_media::wav::write(&r.audio, yamaar_media::SampleFormat::Float32, None)
        .unwrap_or_else(|e| die(e, 1));
    std::fs::write(&pos[2], bytes).unwrap_or_else(|e| die(format!("{}: {e}", pos[2]), 1));
    println!(
        "wrote {}: {} frames at {rate} Hz, {} over-range samples, {} warning(s)",
        pos[2],
        r.audio.frames(),
        r.over_samples,
        r.warnings.len()
    );
}

fn cmd_manager(pos: &[String], opts: &HashMap<String, String>) {
    use yamaar_plugin_engine::{KindFilter, PluginManager, Query, ScanRequest};
    let dir = config_dir(opts);
    let mut m = PluginManager::open(&dir, locate_worker().map(WorkerConfig::new));
    for n in m.take_notes() {
        eprintln!("note: {n}");
    }
    let show = |rows: Vec<yamaar_plugin_engine::Row>| {
        for r in rows {
            println!(
                "{}  {:<10} {}{:<28} {:<20} {}  [{}]",
                r.uid,
                if r.is_instrument {
                    "instrument"
                } else {
                    "effect"
                },
                if r.favorite { "* " } else { "  " },
                r.name,
                r.vendor,
                r.bundle.display(),
                r.status.label()
            );
        }
    };
    let arg = |i: usize| {
        pos.get(i)
            .cloned()
            .unwrap_or_else(|| die("missing argument", 2))
    };
    let done = |r: Result<(), String>| {
        if let Err(e) = r {
            die(e, 1)
        }
    };
    match pos.get(1).map(String::as_str) {
        Some("list") => {
            let kind = match opts.get("kind").map(String::as_str) {
                Some("effect") => KindFilter::Effects,
                Some("instrument") => KindFilter::Instruments,
                None => KindFilter::All,
                Some(o) => die(format!("--kind: '{o}' is not effect or instrument"), 2),
            };
            show(m.query(&Query {
                text: opts.get("search").cloned().unwrap_or_default(),
                kind,
                favorites_only: opts.contains_key("favorites"),
                usable_only: opts.contains_key("usable"),
            }));
        }
        Some("recent") => show(m.recent(20)),
        Some("folders") => {
            for (f, custom) in m.folders() {
                println!("{}{}", f.display(), if custom { "  (custom)" } else { "" });
            }
        }
        Some("favorite") => done(m.set_favorite(&arg(2), true)),
        Some("unfavorite") => done(m.set_favorite(&arg(2), false)),
        Some("enable") => done(m.set_enabled(&arg(2), true)),
        Some("disable") => done(m.set_enabled(&arg(2), false)),
        Some("add-folder") => done(m.add_folder(std::path::Path::new(&arg(2)))),
        Some("remove-folder") => done(m.remove_folder(std::path::Path::new(&arg(2)))),
        Some("scan") => {
            if let Some(f) = opts.get("folder") {
                let _ = m.add_folder(std::path::Path::new(f));
            }
            let job = m
                .start_scan(ScanRequest {
                    validate: !opts.contains_key("no-validate"),
                    force: opts.contains_key("force"),
                    rescan_suspects: opts.contains_key("rescan-suspects"),
                    ..Default::default()
                })
                .unwrap_or_else(|e| die(e, 1));
            let mut shown = 0;
            loop {
                let p = job.progress();
                for l in p.lines.iter().skip(shown) {
                    println!("{l}");
                }
                shown = p.lines.len();
                if p.finished {
                    println!("{} of {} bundle(s) scanned{}", p.done, p.total, if p.cancelled { " (cancelled)" } else { "" });
                    if let Some(a) = &p.aborted {
                        eprintln!("aborted: {a}");
                    }
                    p.persist_errors.iter().for_each(|e| eprintln!("warning: {e}"));
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            job.wait();
        }
        _ => die("usage: manager list|recent|folders|scan|favorite|unfavorite|enable|disable|add-folder|remove-folder ...", 2),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (pos, opts) = split(&args);
    match pos.first().map(|s| s.as_str()) {
        Some("identify") => cmd_identify(&pos, &opts),
        Some("list") => cmd_list(&opts),
        Some("info") => cmd_info(&pos, &opts),
        Some("render") => cmd_render(&pos, &opts),
        Some("manager") => cmd_manager(&pos, &opts),
        _ => die("usage: identify <bundle>... | list | info <class-id> | render <project> <out.wav>   [--config DIR]", 2),
    }
}
