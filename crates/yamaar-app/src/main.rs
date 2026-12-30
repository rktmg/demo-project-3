//! `yamaar` — test and playback tool.
//!
//!   yamaar devices
//!   yamaar tone   [--device ID] [--seconds N] [--rate HZ] [--channels N] [--period FRAMES]
//!   yamaar play   <project> [--assets DIR] [--device ID] [--rate HZ] [--period FRAMES] [--auto]
//!   yamaar render <project> <out.wav> [--assets DIR] [--rate HZ]
//!
//! `play` without --auto reads commands from standard input: play, pause, stop, seek <beats>, loop <startBeat> <endBeat>,
//! loop off, note <pitch> [seconds], status, quit.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use yamaar_app::assets::{load_assets, load_assets_live};
use yamaar_audio_io::{default_backend, Command, LiveSession, StreamConfig, TransportState};
use yamaar_engine::{render_project, RenderSettings, Renderer};

struct Args {
    pos: Vec<String>,
    opts: std::collections::HashMap<String, String>,
    flags: std::collections::HashSet<String>,
}

fn parse(args: &[String]) -> Args {
    let (mut pos, mut opts, mut flags) = (
        Vec::new(),
        std::collections::HashMap::new(),
        std::collections::HashSet::new(),
    );
    let mut i = 0;
    while i < args.len() {
        if let Some(k) = args[i].strip_prefix("--") {
            if k == "auto" {
                flags.insert(k.to_string());
            } else if i + 1 < args.len() {
                opts.insert(k.to_string(), args[i + 1].clone());
                i += 1;
            }
        } else {
            pos.push(args[i].clone());
        }
        i += 1;
    }
    Args { pos, opts, flags }
}

impl Args {
    fn num<T: std::str::FromStr>(&self, k: &str, d: T) -> T {
        self.opts.get(k).and_then(|v| v.parse().ok()).unwrap_or(d)
    }
}

fn die(msg: impl std::fmt::Display) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(1)
}

/// The same devices under the same names as the Audio page, then what only the driver library calls a device.
fn cmd_devices() {
    use yamaar_audio_io::devices::{Manager, Setup};
    use yamaar_audio_io::{DeviceKind, Direction};
    let backend = default_backend().unwrap_or_else(|e| die(e));
    let m = Manager::new(backend, Setup::default());
    println!("back-end: {}", m.backend_name());
    if let Some(e) = &m.list_error {
        die(e);
    }
    for (d, what) in [(Direction::Output, "output"), (Direction::Input, "input")] {
        let line = |e: &yamaar_audio_io::devices::Entry| {
            let mark = if e.is_default { "* " } else { "  " };
            let kind = match e.kind {
                DeviceKind::Virtual => "  (virtual)",
                _ => "",
            };
            println!("{mark}{:<28} {}{kind}", e.id, e.name);
        };
        let (offered, other): (Vec<_>, Vec<_>) = m.entries(d).iter().partition(|e| e.offered);
        println!("{what} devices:");
        if offered.is_empty() {
            println!("  no {what} devices found");
        }
        offered.into_iter().for_each(line);
        if !other.is_empty() {
            println!("not {what} devices, but can be opened by id:");
            other.into_iter().for_each(line);
        }
    }
}

fn open(a: &Args, renderer: Option<Renderer<'static>>, cfg: StreamConfig) -> LiveSession {
    let backend = default_backend().unwrap_or_else(|e| die(e));
    let dev = a.opts.get("device").map(|s| s.as_str());
    let mut s = LiveSession::open(backend.as_ref(), dev, cfg, renderer).unwrap_or_else(|e| die(e));
    s.start().unwrap_or_else(|e| die(e));
    s
}

fn report(s: &mut LiveSession, what: &str) {
    if let Some(e) = s.update() {
        eprintln!("stream error: {e}");
    }
    let t = &s.control.transport;
    let (pl, pr) = t.take_peaks();
    println!(
        "{what}: callbacks={} frames={} xruns={} latency={} frames, peak L={:.3} R={:.3}{}",
        t.callbacks(),
        t.frames_out(),
        s.xruns(),
        t.latency_frames(),
        pl,
        pr,
        if pl == 0.0 && pr == 0.0 {
            "  (silent: nothing reached the device)"
        } else {
            ""
        }
    );
}

fn cmd_tone(a: &Args) {
    let cfg = StreamConfig {
        sample_rate: a.num("rate", 48000),
        channels: a.num("channels", 2),
        period_frames: a.num("period", 512),
    };
    let secs: f64 = a.num("seconds", 3.0);
    let mut s = open(a, None, cfg);
    println!(
        "playing an A-major chord for {secs} s on {} Hz / {} ch ...",
        cfg.sample_rate, cfg.channels
    );
    for p in [57u8, 61, 64] {
        s.control.notes.note_on(p, 100);
    }
    let t = Instant::now();
    while t.elapsed().as_secs_f64() < secs {
        std::thread::sleep(Duration::from_millis(250));
        report(&mut s, "  running");
    }
    s.control.notes.all_off();
    std::thread::sleep(Duration::from_millis(300));
    report(&mut s, "done");
}

fn load_project(a: &Args) -> (yamaar_model::Project, PathBuf) {
    let path = PathBuf::from(a.pos.get(1).unwrap_or_else(|| die("missing project path")));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| die(format!("{}: {e}", path.display())));
    let p = yamaar_project::read_project_bytes(&bytes)
        .unwrap_or_else(|e| die(format!("{}: {e}", path.display())));
    (p, path.parent().map(Path::to_path_buf).unwrap_or_default())
}

fn cmd_render(a: &Args) {
    let (p, dir) = load_project(a);
    let out = a.pos.get(2).unwrap_or_else(|| die("missing output path"));
    let rate: u32 = a.num("rate", 48000);
    let assets = a.opts.get("assets").map(PathBuf::from);
    let (srcs, rep) = load_assets(&p, &dir, assets.as_deref());
    rep.problems.iter().for_each(|m| eprintln!("warning: {m}"));
    let rs = RenderSettings {
        sample_rate: rate,
        tail_seconds: 2.0,
        ..Default::default()
    };
    // hosted plug-ins (CP09d): only classes the scan list allows; settings exactly as saved in the project
    let r = match yamaar_app::plugins::for_project(&p) {
        Some(reg) if yamaar_app::plugins::has_plugin_effects(&p) => {
            let prov = reg.offline_provider(yamaar_plugin_engine::OfflineState::FromProject);
            yamaar_engine::render_project_with(&p, &srcs, &rs, Some(&prov))
        }
        _ => render_project(&p, &srcs, &rs),
    };
    r.warnings.iter().for_each(|m| eprintln!("warning: {m}"));
    if let Some(why) = &r.failure {
        die(format!("nothing was written: a plug-in failed. {why}"));
    }
    let bytes = yamaar_media::wav::write(&r.audio, yamaar_media::SampleFormat::Float32, None)
        .unwrap_or_else(|e| die(e));
    std::fs::write(out, bytes).unwrap_or_else(|e| die(e));
    println!(
        "wrote {out}: {} frames at {rate} Hz, {} over-range samples",
        r.audio.frames(),
        r.over_samples
    );
}

fn cmd_play(a: &Args) {
    let (p, dir) = load_project(a);
    let rate: u32 = a.num("rate", 48000);
    let assets = a.opts.get("assets").map(PathBuf::from);
    let (srcs, rep) = load_assets_live(&p, &dir, assets.as_deref()); // long files stream from disk
    println!("{} audio asset(s) loaded", rep.loaded);
    rep.problems.iter().for_each(|m| eprintln!("warning: {m}"));
    let renderer = Renderer::new_shared(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: rate,
            tail_seconds: 2.0,
            ..Default::default()
        },
    );
    renderer
        .warnings
        .iter()
        .for_each(|m| eprintln!("warning: {m}"));
    println!("{} clip(s) streamed from disk", renderer.streamed_clips());
    let cfg = StreamConfig {
        sample_rate: rate,
        channels: a.num("channels", 2),
        period_frames: a.num("period", 512),
    };
    let clock = yamaar_model::tempo::Clock::of(&p);
    let beat_now = |t: &yamaar_audio_io::TransportHandle| {
        clock.beat(t.audible_position() as f64 / f64::from(rate))
    };
    let mut s = open(a, Some(renderer), cfg);
    let tr = s.control.transport.clone();
    if a.flags.contains("auto") {
        tr.play();
        let mut last = Instant::now() - Duration::from_secs(1);
        loop {
            std::thread::sleep(Duration::from_millis(50));
            if let Some(e) = s.update() {
                die(e);
            }
            if last.elapsed() > Duration::from_millis(500) {
                println!("  beat {:8.3}", beat_now(&tr));
                last = Instant::now();
            }
            if tr.state() == TransportState::Stopped && tr.callbacks() > 10 {
                break;
            }
        }
        report(&mut s, "finished");
        return;
    }
    println!("commands: play pause stop seek <beats> loop <a> <b> | loop off | note <pitch> [sec] | status | quit");
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut line = String::new();
        while std::io::stdin().read_line(&mut line).is_ok_and(|n| n > 0) {
            if tx.send(line.trim().to_string()).is_err() {
                break;
            }
            line.clear();
        }
    });
    let beats = |b: f64| clock.frames(b, f64::from(rate));
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(l) => {
                let w: Vec<&str> = l.split_whitespace().collect();
                match w.as_slice() {
                    ["play"] => {
                        tr.play();
                    }
                    ["pause"] => {
                        tr.pause();
                    }
                    ["stop"] => {
                        tr.stop();
                    }
                    ["seek", b] => {
                        tr.seek(beats(b.parse().unwrap_or(0.0)));
                    }
                    ["loop", "off"] => {
                        tr.send(Command::LoopEnabled(false));
                    }
                    ["loop", x, y] => {
                        tr.send(Command::LoopStart(beats(x.parse().unwrap_or(0.0))));
                        tr.send(Command::LoopEnd(beats(y.parse().unwrap_or(0.0))));
                        tr.send(Command::LoopEnabled(true));
                    }
                    ["note", pitch, rest @ ..] => {
                        let pitch: u8 = pitch.parse().unwrap_or(60);
                        s.control.notes.note_on(pitch, 100);
                        let n = s.control.notes.clone();
                        let secs: f64 = rest.first().and_then(|x| x.parse().ok()).unwrap_or(0.5);
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_secs_f64(secs));
                            n.note_off(pitch);
                        });
                    }
                    ["status"] => println!("{:?} beat {:.3}", tr.state(), beat_now(&tr)),
                    ["quit"] | ["exit"] => break,
                    [] => {}
                    _ => println!("unknown command"),
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
        if let Some(e) = s.update() {
            eprintln!("stream error: {e}");
        }
    }
    report(&mut s, "bye");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a = parse(&args);
    match a.pos.first().map(|s| s.as_str()) {
        Some("devices") => cmd_devices(),
        Some("tone") => cmd_tone(&a),
        Some("play") => cmd_play(&a),
        Some("render") => cmd_render(&a),
        _ => {
            eprintln!("usage: yamaar devices | tone | play <project> [--auto] | render <project> <out.wav>   (see source header for options)");
            std::process::exit(2);
        }
    }
    yamaar_app::plugins::shutdown(); // hosted plug-ins (CP09d): release them and clear the scan list marks
}
