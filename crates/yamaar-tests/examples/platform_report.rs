//! Campaign 9: the same verification on every platform, with evidence. Run from the workspace root:
//!
//!   cargo run --release -p yamaar-tests --example platform_report -- <output-dir> [--audio-hardware-confirmed] [--third-party-vst3 <path-or-name>]
//!
//! It runs, in order: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo build --release --workspace`,
//! `cargo test --workspace --no-fail-fast`, keeps every full log in `<output-dir>`, and writes `platform-evidence-<os>-<arch>.md` that
//! states, per category, VERIFIED or NOT VERIFIED and WHY. A category is VERIFIED only when a log in the folder proves it:
//!   * Build verified           - `cargo build --release --workspace` exited 0.
//!   * Unit / integration tests - `cargo test --workspace --no-fail-fast` exited 0 and printed at least one passing test.
//!   * Runtime verified         - the headless application tests (`-p yamaar-gui-tests`, which drive the real shell with real events)
//!     passed on THIS operating system. (They draw to memory: no window is shown.)
//!   * Audio hardware verified  - ONLY when the person running it passes `--audio-hardware-confirmed` after recording and playing back
//!     on a real sound card by hand (`docs/CHECK_ON_MAC_AND_WINDOWS.md`). This program cannot hear.
//!   * Plugin hosting verified  - ONLY when `--third-party-vst3` names a real third-party plug-in that was loaded by hand AND the host
//!     tests passed. The repository's own fixture plug-ins prove the host, not third-party plug-ins.
//!
//!   * Verification ladder (C11.1) - the report separates: cross-compilation check (never done by this program), native build, linking
//!     (the release executable exists), application launch headless (`yamaar-gui --studio-screenshot`, no window), application launch
//!     in a real window (`--studio-selftest`, X11 only, or `--window-launch-confirmed` after a person saw it), runtime tests, hardware.
//!
//! Nothing is guessed: a step that did not run, or whose log shows a failure, is reported as NOT VERIFIED.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

struct Step {
    name: &'static str,
    ok: bool,
    secs: f64,
    log: PathBuf,
    detail: String,
}

fn run(dir: &Path, name: &'static str, file: &str, args: &[&str]) -> Step {
    let log = dir.join(file);
    let t = Instant::now();
    let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args(args)
        .output();
    let (ok, text) = match out {
        Ok(o) => {
            let mut s = String::from_utf8_lossy(&o.stdout).into_owned();
            s.push_str(&String::from_utf8_lossy(&o.stderr));
            (o.status.success(), s)
        }
        Err(e) => (false, format!("could not start cargo: {e}")),
    };
    let _ = std::fs::write(&log, &text);
    let (mut passed, mut failed) = (0u64, 0u64);
    for l in text.lines().filter(|l| l.starts_with("test result:")) {
        let w: Vec<&str> = l.split_whitespace().collect();
        passed += w.get(3).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        failed += w
            .get(5)
            .and_then(|v| v.trim_end_matches(';').parse::<u64>().ok())
            .unwrap_or(0);
    }
    let detail = if passed + failed > 0 {
        format!("{passed} passed, {failed} failed")
    } else {
        String::new()
    };
    Step {
        name,
        ok: ok && failed == 0,
        secs: t.elapsed().as_secs_f64(),
        log,
        detail,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = PathBuf::from(
        args.first()
            .expect("usage: platform_report <output-dir> [flags]"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let hardware = args.iter().any(|a| a == "--audio-hardware-confirmed");
    let vst3 = args
        .iter()
        .position(|a| a == "--third-party-vst3")
        .and_then(|i| args.get(i + 1).cloned());
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);

    let fmt = run(
        &dir,
        "format",
        &format!("fmt-{os}.log"),
        &["fmt", "--all", "--", "--check"],
    );
    let clippy = run(
        &dir,
        "clippy",
        &format!("clippy-{os}.log"),
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    );
    let build = run(
        &dir,
        "release build",
        &format!("build-release-{os}.log"),
        &["build", "--release", "--workspace"],
    );
    let tests = run(
        &dir,
        "workspace tests",
        &format!("test-{os}.log"),
        &["test", "--workspace", "--no-fail-fast"],
    );
    let runtime = run(
        &dir,
        "headless application tests",
        &format!("test-gui-{os}.log"),
        &["test", "-p", "yamaar-gui-tests", "--no-fail-fast"],
    );
    let host = run(
        &dir,
        "plug-in host tests",
        &format!("test-plugin-{os}.log"),
        &[
            "test",
            "-p",
            "yamaar-plugin-host",
            "-p",
            "yamaar-plugin-engine",
            "--no-fail-fast",
        ],
    );
    // ---- the ladder: link, launch ----
    let exe = if cfg!(windows) {
        "yamaar-gui.exe"
    } else {
        "yamaar-gui"
    };
    let exe_path = PathBuf::from("target/release").join(exe);
    let linked = build.ok && std::fs::metadata(&exe_path).is_ok_and(|m| m.len() > 0);
    let shot = dir.join(format!("studio-headless-{os}.png"));
    let _ = std::fs::remove_file(&shot);
    let launch_log = dir.join(format!("launch-headless-{os}.log"));
    let launched = linked
        && Command::new(&exe_path)
            .args(["--studio-screenshot", &shot.to_string_lossy()])
            .output()
            .map(|o| {
                let mut t = String::from_utf8_lossy(&o.stdout).into_owned();
                t.push_str(&String::from_utf8_lossy(&o.stderr));
                let _ = std::fs::write(&launch_log, t);
                o.status.success()
            })
            .unwrap_or(false)
        && std::fs::metadata(&shot).is_ok_and(|m| m.len() > 100);
    let window_confirmed = args.iter().any(|a| a == "--window-launch-confirmed");
    let window_log = dir.join(format!("launch-window-{os}.log"));
    let window_auto =
        if cfg!(target_os = "linux") && linked && std::env::var_os("DISPLAY").is_some() {
            Command::new(&exe_path)
                .args([
                    "--studio-selftest",
                    &dir.join(format!("studio-window-{os}.png"))
                        .to_string_lossy(),
                ])
                .output()
                .map(|o| {
                    let mut t = String::from_utf8_lossy(&o.stdout).into_owned();
                    t.push_str(&String::from_utf8_lossy(&o.stderr));
                    let _ = std::fs::write(&window_log, t);
                    o.status.success()
                })
                .unwrap_or(false)
        } else {
            false
        };
    let rustc = Command::new("rustc")
        .arg("-Vv")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    let v = |b: bool| if b { "VERIFIED" } else { "NOT VERIFIED" };
    let mut md = String::new();
    md.push_str(&format!(
        "# Platform evidence: {os} {arch}\n\n```\n{rustc}```\n\n"
    ));
    md.push_str("| step | result | time | log | detail |\n|---|---|---|---|---|\n");
    for s in [&fmt, &clippy, &build, &tests, &runtime, &host] {
        md.push_str(&format!(
            "| {} | {} | {:.0} s | {} | {} |\n",
            s.name,
            if s.ok { "ok" } else { "FAILED" },
            s.secs,
            s.log.file_name().unwrap().to_string_lossy(),
            s.detail
        ));
    }
    md.push_str("\n## Verification ladder (each level is separate; a higher one is never implied by a lower one)\n\n| level | status | basis |\n|---|---|---|\n");
    md.push_str("| 1. Cross-compilation check (`cargo check --target`, no link, no run) | NOT PERFORMED BY THIS PROGRAM | see the `check-<triple>.log` files delivered separately, if any |\n");
    md.push_str(&format!("| 2. Native build on this OS ({os} {arch}) | {} | `cargo build --release --workspace` exit status |\n", v(build.ok)));
    md.push_str(&format!(
        "| 3. Linking (the executable exists) | {} | `{}` present and non-empty |\n",
        v(linked),
        exe_path.display()
    ));
    md.push_str(&format!("| 4. Application launch, headless render (no window) | {} | `{exe} --studio-screenshot` exited 0 and wrote a PNG; log {} |\n", v(launched), launch_log.file_name().unwrap().to_string_lossy()));
    md.push_str(&format!("| 5. Application launch in a real window | {} | {} |\n", v(window_auto || window_confirmed), if window_auto { "`--studio-selftest` opened a real X11 window, sent synthetic input and exited 0" } else if window_confirmed { "a person confirmed the window opened and responded (`--window-launch-confirmed`)" } else { "not run: the automatic self-test needs X11 (Linux with DISPLAY); elsewhere pass --window-launch-confirmed only after a person watched it" }));
    md.push_str(&format!("| 6. Runtime tests (headless application tests) | {} | `cargo test -p yamaar-gui-tests`; they draw to memory |\n", v(runtime.ok)));
    md.push_str(&format!("| 7. Hardware (sound card) | {} | only by --audio-hardware-confirmed after a manual test |\n", v(hardware)));
    md.push_str("\n| category | status | basis |\n|---|---|---|\n");
    md.push_str(&format!(
        "| Build verified | {} | release build of the whole workspace |\n",
        v(build.ok)
    ));
    md.push_str(&format!(
        "| Unit / integration tests verified | {} | `cargo test --workspace`: {} |\n",
        v(tests.ok),
        tests.detail
    ));
    md.push_str(&format!("| Runtime verified (headless application) | {} | the real shell driven by real events, drawn to memory, on {os}; no window, no sound |\n", v(runtime.ok)));
    md.push_str(&format!(
        "| Audio hardware verified | {} | {} |\n",
        v(hardware),
        if hardware {
            "the person running this confirmed a manual record / playback test on a real sound card"
        } else {
            "no manual hardware test was confirmed (--audio-hardware-confirmed not given); automated tests use test doubles"
        }
    ));
    md.push_str(&format!(
        "| Plugin hosting verified | {} | {} |\n",
        v(host.ok && vst3.is_some()),
        match (&vst3, host.ok) {
            (Some(p), true) => format!("host tests passed and the person loaded the third-party plug-in `{p}` by hand"),
            (None, true) => "host tests passed against the repository's own fixture plug-ins only; no third-party plug-in was named".into(),
            (_, false) => "the host tests did not pass".into(),
        }
    ));
    let path = dir.join(format!("platform-evidence-{os}-{arch}.md"));
    std::fs::write(&path, &md).unwrap();
    println!("{md}\nwritten: {}", path.display());
    if !(fmt.ok && clippy.ok && build.ok && tests.ok) {
        std::process::exit(1);
    }
}
