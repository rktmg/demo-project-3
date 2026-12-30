//! CP09c: the `yamaar-plugin-scan` program end to end: output, exit codes, the saved list across runs.
mod common;
use common::*;
use std::process::Command;

fn run(args: &[&str]) -> (i32, String) {
    let o = Command::new(scan_program()).args(args).output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into_owned(),
    )
}

#[test]
fn scan_validate_exit_codes_and_the_saved_list() {
    let d = test_dir("cli");
    let cfg = test_dir("cli-cfg");
    let good = bundle(&d, "GoodCli");
    let bad = bundle(&d, "CrashOnEntry");
    let w = worker_path();
    let (w, cfgs) = (w.to_str().unwrap(), cfg.to_str().unwrap());
    let common = ["--worker", w, "--config-dir", cfgs, "--scan-timeout", "10"];

    let (code, out) = run(&[&common[..], &["--folder", d.to_str().unwrap()]].concat());
    assert_eq!(code, 1, "{out}");
    let how = if cfg!(windows) {
        "exception 0xC0000005"
    } else {
        "signal 11"
    };
    assert!(
        out.contains(&format!("CrashOnEntry.vst3: crashed: {how} while scanning")),
        "{out}"
    );
    assert!(
        out.contains("GoodCli.vst3: ok") && out.contains("YamAar Test Synth"),
        "{out}"
    );
    assert!(out.contains("2 bundle(s), 1 not ok"), "{out}");
    assert!(cfg.join("plugin-scan.json").exists());

    // second run: the suspect is not tried again, the good result comes from the saved list
    let (code, out) = run(&[&common[..], &["--folder", d.to_str().unwrap()]].concat());
    assert_eq!(code, 1);
    assert!(out.contains("skipped (suspect"), "{out}");
    assert!(out.contains("0 worker(s) started"), "{out}");

    // --list shows what is saved without a worker
    let (code, out) = run(&["--list", "--config-dir", cfgs]);
    assert_eq!(code, 0);
    assert!(out.contains("[crashed]") && out.contains("[ok]"), "{out}");

    // only the good bundle: exit 0, with validation
    let (code, out) = run(&[
        &common[..],
        &["--validate", "--force", good.to_str().unwrap()],
    ]
    .concat());
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("validated: 8 blocks"), "{out}");
    let _ = bad;
}

#[test]
fn usage_errors_are_exit_code_2() {
    let (code, out) = run(&["--no-such-option"]);
    assert_eq!(code, 2, "{out}");
    let (code, _) = run(&["--scan-timeout", "abc"]);
    assert_eq!(code, 2);
    let (code, _) = run(&["--scan-timeout", "0"]);
    assert_eq!(code, 2);
    let (code, out) = run(&[
        "--worker",
        "/nonexistent/worker",
        "--no-store",
        "/tmp/none.vst3",
    ]);
    assert_eq!(
        code, 1,
        "a worker that cannot start is a failed scan, not a crash: {out}"
    );
    assert!(
        out.contains("no worker") || out.contains("scan stopped"),
        "{out}"
    );
    let (code, out) = run(&["--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("usage:"));
}

#[cfg(unix)] // links need a privilege on Windows
#[test]
fn an_installed_copy_finds_the_worker_beside_it_also_through_a_link() {
    let d = test_dir("installed");
    let (install, bin, plugins) = (d.join("opt"), d.join("bin"), d.join("plugins"));
    for p in [&install, &bin, &plugins] {
        std::fs::create_dir_all(p).unwrap();
    }
    bundle(&plugins, "Installed");
    let scanner = install.join("yamaar-plugin-scan");
    std::fs::copy(scan_program(), &scanner).unwrap();
    std::os::unix::fs::symlink(&scanner, bin.join("scan")).unwrap();
    let scan = |program: &std::path::Path, cfg: &str| {
        let start = || {
            Command::new(program)
                .env_remove("YAMAAR_PLUGIN_WORKER")
                .current_dir(&d)
                .args(["--folder", plugins.to_str().unwrap(), "--config-dir"])
                .arg(d.join(cfg))
                .output()
        };
        // Another test of this program may be starting a process at the moment the copy above is written; that process then
        // holds the file open for writing until it has started, and Linux does not run such a file.
        for _ in 0..100 {
            match start() {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(std::time::Duration::from_millis(20))
                }
                r => return r.unwrap(),
            }
        }
        panic!("the copied program cannot be started")
    };
    // no worker beside it: said so, nothing is guessed from the current folder or PATH
    let o = scan(&scanner, "cfg-none");
    assert!(
        !o.status.success() && String::from_utf8_lossy(&o.stdout).contains("was not found"),
        "{o:?}"
    );
    std::fs::copy(worker_path(), install.join("yamaar-plugin-worker")).unwrap();
    for (i, program) in [scanner.clone(), bin.join("scan")].iter().enumerate() {
        let o = scan(program, &format!("cfg-{i}"));
        let out = String::from_utf8_lossy(&o.stdout);
        assert!(out.contains("Installed.vst3: ok"), "{o:?}");
    }
}
