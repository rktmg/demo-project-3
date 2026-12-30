//! CP09c: the client against workers that misbehave in the protocol itself. The "workers" are shell scripts that write
//! pre-made bytes - no plug-in and no host code involved. Linux (needs /bin/sh).
#![cfg(unix)]
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use yamaar_plugin_sandbox::build_id::WORKER_BUILD_ID;
use yamaar_plugin_sandbox::client::{FailureKind, WorkerClient, WorkerConfig};
use yamaar_plugin_sandbox::crc::crc32;
use yamaar_plugin_sandbox::protocol::{encode, Message, MAGIC, VERSION};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-fake-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn frame(version: u16, t: u8, payload: &[u8], good_crc: bool) -> Vec<u8> {
    let mut f = Vec::new();
    f.extend_from_slice(&MAGIC);
    f.extend_from_slice(&version.to_le_bytes());
    f.push(t);
    f.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    f.extend_from_slice(payload);
    let c = crc32(&f) ^ if good_crc { 0 } else { 1 };
    f.extend_from_slice(&c.to_le_bytes());
    f
}

fn hello() -> Vec<u8> {
    hello_from(VERSION, WORKER_BUILD_ID)
}
fn hello_from(protocol: u16, build: u64) -> Vec<u8> {
    encode(&Message::Hello {
        protocol,
        pid: 1,
        build,
    })
    .unwrap()
}
fn pong() -> Vec<u8> {
    encode(&Message::Pong).unwrap()
}

/// A worker script: `files` are written next to it (`a.bin`, ...), `body` is shell code run in that folder.
/// Spawns a fake worker script. Under a parallel test run another test can fork while this script is still open for
/// writing, and exec then fails with ETXTBSY ("Text file busy"); that is a race in the test setup, not in the client,
/// so the spawn is retried for that error only.
fn spawn_script(
    cfg: &WorkerConfig,
) -> Result<WorkerClient, yamaar_plugin_sandbox::client::Failure> {
    let mut last = None;
    for _ in 0..50 {
        match WorkerClient::spawn(cfg) {
            Err(e) if format!("{e:?}").contains("Text file busy") => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(20));
            }
            other => return other,
        }
    }
    Err(last.expect("at least one attempt"))
}

fn script(d: &Path, files: &[(&str, Vec<u8>)], body: &str) -> WorkerConfig {
    for (n, b) in files {
        std::fs::write(d.join(n), b).unwrap();
    }
    let p = d.join("worker.sh");
    std::fs::write(&p, format!("#!/bin/sh\ncd \"{}\"\n{body}\n", d.display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut c = WorkerConfig::new(p);
    c.hello_timeout = Duration::from_secs(3);
    c.grace = Duration::from_millis(400);
    c.reap_timeout = Duration::from_secs(3);
    c
}

fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .is_ok_and(|t| !t[t.rfind(')').unwrap() + 2..].starts_with(['Z', 'X']))
}

fn ping(
    c: &mut WorkerClient,
    secs: f64,
) -> Result<Message, yamaar_plugin_sandbox::client::Failure> {
    c.request(
        &Message::Ping,
        Duration::from_secs_f64(secs),
        &AtomicBool::new(false),
    )
}

#[test]
fn a_well_behaved_fake_worker_works() {
    let d = dir("good");
    let cfg = script(
        &d,
        &[("h", hello()), ("p", pong())],
        "cat h; sleep 0.2; cat p; cat > /dev/null",
    );
    let mut c = spawn_script(&cfg).unwrap();
    assert_eq!(ping(&mut c, 3.0).unwrap(), Message::Pong);
    let pid = c.pid();
    c.shutdown().ok();
    assert!(!alive(pid));
}

#[test]
fn every_kind_of_bad_frame_is_refused_and_the_worker_is_ended() {
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("garbage", b"GARBAGE-GARBAGE-GARBAGE".to_vec()),
        ("bad_crc", frame(VERSION, 8, &[], false)),
        ("wrong_version", frame(VERSION + 1, 8, &[], true)),
        ("unknown_type", frame(VERSION, 200, &[], true)),
        ("huge_length", {
            let mut f = Vec::new();
            f.extend_from_slice(&MAGIC);
            f.extend_from_slice(&VERSION.to_le_bytes());
            f.push(8);
            f.extend_from_slice(&u32::MAX.to_le_bytes());
            f
        }),
        ("pong_with_payload", frame(VERSION, 8, &[1, 2, 3], true)),
        (
            "scan_result_lying_count",
            frame(VERSION, 3, &[0xff, 0xff, 0, 0, 0, 0, 0], true),
        ),
        ("truncated", pong()[..6].to_vec()),
    ];
    for (name, bytes) in cases {
        let d = dir(name);
        let cfg = script(
            &d,
            &[("h", hello()), ("b", bytes)],
            "cat h; sleep 0.2; cat b; sleep 30",
        );
        let mut c = spawn_script(&cfg).unwrap();
        let pid = c.pid();
        let t = Instant::now();
        let r = ping(&mut c, 5.0);
        let f = r.err().unwrap_or_else(|| panic!("{name}: accepted"));
        assert!(
            t.elapsed() < Duration::from_secs(8),
            "{name}: not bounded ({:?})",
            t.elapsed()
        );
        assert!(
            matches!(f.kind, FailureKind::InvalidOutput(_))
                || matches!(
                    f.kind,
                    FailureKind::Exited { .. } | FailureKind::Crashed { .. }
                )
                || (name == "truncated" && matches!(f.kind, FailureKind::Timeout)),
            "{name}: {:?}",
            f.kind
        );
        assert!(f.unreaped_pid.is_none(), "{name}");
        assert!(!alive(pid), "{name}: the untrusted worker was left running");
    }
}

#[test]
fn a_frame_that_is_not_a_reply_to_the_request_is_distrusted_by_the_scan_layer_but_decoded_by_the_client(
) {
    // the client hands any valid message up; the session layer decides (`ask` with an expected kind refuses the wrong one)
    let d = dir("wrongkind");
    let cfg = script(
        &d,
        &[("h", hello()), ("p", pong())],
        "cat h; sleep 0.2; cat p; sleep 30",
    );
    let mut c = spawn_script(&cfg).unwrap();
    let pid = c.pid();
    let f = c
        .ask(
            &Message::Scan { path: "/x".into() },
            Duration::from_secs(5),
            &AtomicBool::new(false),
            |m| matches!(m, Message::ScanResult { .. }),
        )
        .err()
        .unwrap();
    assert!(
        matches!(f.kind, FailureKind::InvalidOutput(_)),
        "{:?}",
        f.kind
    );
    assert!(!alive(pid));
}

#[test]
fn bad_hellos() {
    // wrong protocol number
    let d = dir("hello_version");
    let bad = hello_from(VERSION + 7, WORKER_BUILD_ID);
    let cfg = script(&d, &[("h", bad)], "cat h; sleep 30");
    let f = spawn_script(&cfg).err().unwrap();
    assert!(
        matches!(f.kind, FailureKind::Incompatible(_)),
        "{:?}",
        f.kind
    );
    // something else first
    let d = dir("hello_other");
    let cfg = script(&d, &[("p", pong())], "cat p; sleep 30");
    assert!(matches!(
        spawn_script(&cfg).err().unwrap().kind,
        FailureKind::InvalidOutput(_)
    ));
    // nothing at all, and the process stays
    let d = dir("hello_silent");
    let mut cfg = script(&d, &[], "exec sleep 30");
    cfg.hello_timeout = Duration::from_millis(400);
    let t = Instant::now();
    let f = spawn_script(&cfg).err().unwrap();
    assert!(matches!(f.kind, FailureKind::Timeout));
    assert!(t.elapsed() < Duration::from_secs(5));
    assert!(f.unreaped_pid.is_none());
    // leaves at once
    let d = dir("hello_exit");
    let cfg = script(&d, &[], "exit 3");
    assert!(matches!(
        spawn_script(&cfg).err().unwrap().kind,
        FailureKind::Exited { code: Some(3) }
    ));
    // a worker that cannot be started at all
    let mut cfg = WorkerConfig::new("/nonexistent/yamaar-worker");
    cfg.hello_timeout = Duration::from_millis(200);
    assert!(matches!(
        spawn_script(&cfg).err().unwrap().kind,
        FailureKind::Io(_)
    ));
}

#[test]
fn silence_after_hello_is_a_timeout_and_the_worker_is_stopped() {
    let d = dir("silent");
    let cfg = script(&d, &[("h", hello())], "cat h; exec sleep 60");
    let mut c = spawn_script(&cfg).unwrap();
    let pid = c.pid();
    let t = Instant::now();
    let f = ping(&mut c, 0.5).err().unwrap();
    assert!(matches!(f.kind, FailureKind::Timeout), "{:?}", f.kind);
    assert!(t.elapsed() < Duration::from_secs(6), "{:?}", t.elapsed());
    assert!(
        !alive(pid),
        "a worker that ignores the end of its input is killed"
    );
    assert!(f.unreaped_pid.is_none());
}

#[test]
fn a_worker_that_dies_by_signal_or_code_is_told_apart() {
    let d = dir("sig");
    let cfg = script(&d, &[("h", hello())], "cat h; sleep 0.3; kill -9 $$");
    let mut c = spawn_script(&cfg).unwrap();
    assert!(matches!(
        ping(&mut c, 5.0).err().unwrap().kind,
        FailureKind::Crashed { signal: 9 }
    ));
    let d = dir("code");
    let cfg = script(&d, &[("h", hello())], "cat h; sleep 0.3; exit 42");
    let mut c = spawn_script(&cfg).unwrap();
    assert!(matches!(
        ping(&mut c, 5.0).err().unwrap().kind,
        FailureKind::Exited { code: Some(42) }
    ));
}

#[test]
fn a_stderr_flood_neither_blocks_the_worker_nor_grows_memory() {
    let d = dir("flood");
    // 6 MB on stderr (far over any pipe buffer), then a reply, then it leaves with an error
    let cfg = script(&d, &[("h", hello()), ("p", pong())], "cat h; head -c 6000000 /dev/zero | tr '\\0' 'x' >&2; echo THE-END >&2; cat p; sleep 0.3; exit 9");
    let mut c = spawn_script(&cfg).unwrap();
    assert_eq!(
        ping(&mut c, 20.0).unwrap(),
        Message::Pong,
        "the worker was not blocked by its own stderr"
    );
    let f = ping(&mut c, 5.0).err().unwrap();
    assert!(matches!(f.kind, FailureKind::Exited { code: Some(9) }));
    assert!(
        f.stderr_tail.len() <= 10 * 1024,
        "{} bytes kept",
        f.stderr_tail.len()
    );
    assert!(
        f.stderr_tail.contains("THE-END"),
        "the END of stderr is what is kept"
    );
}

#[test]
fn cancelling_stops_the_worker() {
    let d = dir("cancel");
    let cfg = script(&d, &[("h", hello())], "cat h; exec sleep 60");
    let mut c = spawn_script(&cfg).unwrap();
    let pid = c.pid();
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        c2.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let f = c
        .request(&Message::Ping, Duration::from_secs(30), &cancel)
        .err()
        .unwrap();
    assert!(matches!(f.kind, FailureKind::Cancelled));
    assert!(!alive(pid));
}

#[test]
fn dropping_a_client_ends_the_worker() {
    let d = dir("drop");
    let cfg = script(&d, &[("h", hello())], "cat h; exec sleep 60");
    let c = spawn_script(&cfg).unwrap();
    let pid = c.pid();
    drop(c);
    assert!(
        !alive(pid),
        "Drop is only the last line of defence, but it works"
    );
}

/// A `yamaar-plugin-worker` left over from another build must not be used: the protocol number alone would not notice (it
/// rarely changes), so the hello carries the worker's build revision and the application checks it.
#[test]
fn a_worker_from_another_build_is_refused_with_the_way_out() {
    let d = dir("hello_abi");
    let cfg = script(
        &d,
        &[("h", hello_from(VERSION, WORKER_BUILD_ID ^ 1))],
        "cat h; sleep 30",
    );
    let f = spawn_script(&cfg).err().unwrap();
    let FailureKind::Incompatible(why) = &f.kind else {
        panic!(
            "a worker from another build must be refused, not {:?}",
            f.kind
        );
    };
    assert!(
        why.contains(&format!("{:016x}", WORKER_BUILD_ID ^ 1)),
        "{why}"
    );
    assert!(why.contains(&format!("{WORKER_BUILD_ID:016x}")), "{why}");
    // the text the user sees says how to put it right
    let shown = f.kind.to_string();
    assert!(
        shown.contains("cargo build --release -p yamaar-app -p yamaar-plugin-worker"),
        "{shown}"
    );
    // the worker was stopped and reaped, not left behind
    assert_eq!(f.unreaped_pid, None);
}

/// A worker from a build before the hello carried a revision speaks the older frame version; it is refused the same way.
#[test]
fn a_worker_from_before_the_revision_existed_is_refused_as_an_older_build() {
    let d = dir("hello_old_frame");
    // an old worker's frames carry the old protocol number in the header
    let old = frame(VERSION - 1, 1, &[1, 0, 0, 0, 0, 0], true);
    let cfg = script(&d, &[("h", old)], "cat h; sleep 30");
    let f = spawn_script(&cfg).err().unwrap();
    let FailureKind::Incompatible(why) = &f.kind else {
        panic!("an older worker must be refused, not {:?}", f.kind);
    };
    assert!(why.contains("older build"), "{why}");
}

/// The check made before the first plug-in is loaded names the file and says what is wrong with it, whatever it is.
#[test]
fn the_start_up_check_tells_a_missing_a_wrong_and_an_old_worker_apart() {
    use std::os::unix::fs::PermissionsExt;
    use yamaar_plugin_sandbox::client::check_worker;
    let d = dir("check");
    let gone = d.join("nowhere");
    let e = check_worker(&gone).unwrap_err();
    assert!(e.contains("nowhere") && e.contains("does not exist"), "{e}");
    let e = check_worker(&d).unwrap_err();
    assert!(e.contains("not a program"), "{e}");
    // a file that may not be run
    let plain = d.join("plain.txt");
    std::fs::write(&plain, "hello").unwrap();
    let e = check_worker(&plain).unwrap_err();
    assert!(e.contains("cannot be started"), "{e}");
    // a program, but not ours
    let e = check_worker(std::path::Path::new("/bin/true")).unwrap_err();
    assert!(e.contains("is not a YamAarStudio plug-in worker"), "{e}");
    // ours, from another build
    let old = d.join("old-worker");
    std::fs::write(d.join("hello"), hello_from(VERSION, 7)).unwrap();
    std::fs::write(
        &old,
        format!("#!/bin/sh\ncat '{}'; sleep 30\n", d.join("hello").display()),
    )
    .unwrap();
    std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755)).unwrap();
    let e = check_worker(&old).unwrap_err();
    assert!(
        e.contains("another build") && e.contains("cargo build --release"),
        "{e}"
    );
}
