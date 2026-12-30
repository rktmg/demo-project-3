//! Security regression (Campaign 10, finding S-1): the plug-in worker maps the same file as the host. A hostile worker can shrink the file
//! (`ftruncate`) while the host still has it mapped; the host's next read of a page past the new end raises SIGBUS and kills the whole
//! DAW (or its audio thread). The mapping must make that impossible, and the file must not be reachable by other users.
//! The experiment runs in a child process so a fatal signal is observed instead of ending the test run.
#![cfg(all(unix, target_os = "linux"))]

use std::os::unix::process::ExitStatusExt;
use std::process::Command;
use yamaar_shm::link::*;

const CFG: Config = Config {
    slots: 8,
    max_frames: 4096,
    max_events: 64,
    max_points: 64,
};

fn child() {
    let path = std::env::temp_dir().join(format!("yamaar-shm-trunc-{}", std::process::id()));
    let host = Link::create(&path, CFG).unwrap();
    let worker = Link::open(host.path()).unwrap();
    // the hostile worker shrinks the file through its own handle (it knows the path or its descriptor)
    let hostile = std::fs::OpenOptions::new().write(true).open(&path);
    let shrunk = hostile.and_then(|f| f.set_len(0)).is_ok();
    host.unlink();
    // the host now reads the far end of the block, as it does for the last slot / the blob
    let mut a = vec![0f32; CFG.max_frames as usize];
    let mut b = vec![0f32; CFG.max_frames as usize];
    host.read_audio(7, &mut a, &mut b);
    let _ = host.read_blob();
    let _ = worker.read_blob();
    // exit code 0: the read survived; 42 tells the parent the shrink itself was refused
    std::process::exit(if shrunk { 0 } else { 42 });
}

#[test]
fn a_worker_cannot_shrink_the_shared_file_under_the_host() {
    if std::env::var("YAMAAR_SHM_TRUNC_CHILD").is_ok() {
        return child();
    }
    let exe = std::env::current_exe().unwrap();
    let out = Command::new(exe)
        .args([
            "--exact",
            "a_worker_cannot_shrink_the_shared_file_under_the_host",
            "--nocapture",
        ])
        .env("YAMAAR_SHM_TRUNC_CHILD", "1")
        .output()
        .unwrap();
    // The child process is the test binary itself: `child()` is entered via the env var and calls process::exit.
    assert_ne!(
        out.status.signal(),
        Some(7),
        "SIGBUS: a worker shrank the shared file and the host crashed reading it"
    );
    assert!(
        out.status.code() == Some(42) || out.status.code() == Some(0),
        "unexpected child status {:?}",
        out.status
    );
}

#[test]
fn the_shared_file_is_private_to_the_owner() {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::temp_dir().join(format!("yamaar-shm-mode-{}", std::process::id()));
    let host = Link::create(&path, CFG).unwrap();
    // read the mode while the name still exists (the memfd route has no name: then there is nothing to reach)
    if let Ok(md) = std::fs::metadata(&path) {
        assert_eq!(
            md.permissions().mode() & 0o077,
            0,
            "group/other can open it"
        );
    }
    drop(host);
}
