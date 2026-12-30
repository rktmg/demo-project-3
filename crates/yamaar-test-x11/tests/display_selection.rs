//! C11.1 regression: `xvfb()` must survive display numbers that Xvfb refuses.
//!
//! Root cause of the Campaign 11 full-suite failures `in_process_editor_story` / `out_of_process_editor_story_...`: the harness chose
//! its display from `/tmp/.X11-unix/X<d>` alone. Killed Xvfb servers leave `/tmp/.X<d>-lock` behind (497 of them had piled up); when
//! the pid inside such a lock now belongs to a LIVE process, Xvfb refuses the display ("Server is already active"), no socket ever
//! appears, the harness waited 10 s and then panicked on `lock.take().unwrap()` in its second loop iteration.
#![cfg(target_os = "linux")]

use std::path::PathBuf;

fn lock(d: usize) -> PathBuf {
    PathBuf::from(format!("/tmp/.X{d}-lock"))
}

#[test]
fn a_display_whose_lock_names_a_live_process_is_skipped_not_waited_for() {
    // a private range nobody else uses; poison its first three displays exactly like a stale lock whose pid was reused
    let first = 4000 + (std::process::id() as usize % 1000) * 3;
    let mut poisoned = vec![];
    for n in 0..3 {
        let p = lock(first + n);
        assert!(!p.exists(), "range in use: {p:?}");
        std::fs::write(&p, format!("{:>10}\n", std::process::id())).unwrap();
        poisoned.push(p);
    }
    let t = std::time::Instant::now();
    let x = yamaar_test_x11::xvfb_at(first);
    let took = t.elapsed();
    let shown = std::env::var("DISPLAY").unwrap_or_default();
    for p in &poisoned {
        let _ = std::fs::remove_file(p);
    }
    let x = x.expect("Xvfb must start on a display that is not refused");
    assert_eq!(
        shown,
        format!(":{}", first + 3),
        "the three refused displays are skipped"
    );
    assert!(
        took.as_secs() < 8,
        "took {took:?}: refused displays were waited for"
    );
    drop(x);
}

#[test]
fn a_stopped_server_leaves_no_lock_or_socket_behind() {
    let x = yamaar_test_x11::xvfb().expect("Xvfb");
    let d = std::env::var("DISPLAY").unwrap();
    let n: usize = d[1..].parse().unwrap();
    assert!(lock(n).exists(), "a running server holds its lock");
    drop(x);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(
        !lock(n).exists(),
        "the lock of :{n} must be gone after the server was stopped"
    );
    assert!(!std::path::Path::new(&format!("/tmp/.X11-unix/X{n}")).exists());
}

/// Campaign 11.1, found by the serial full-suite run: 373 sockets of dead servers in `/tmp/.X11-unix` made every candidate display
/// look "in use", so the harness gave up with "Xvfb could not be started" although nothing was running there.
#[test]
fn a_display_with_a_dead_servers_lock_and_socket_is_cleaned_and_used() {
    let first = 4100 + (std::process::id() as usize % 100) * 3;
    let (l, s) = (
        lock(first),
        PathBuf::from(format!("/tmp/.X11-unix/X{first}")),
    );
    assert!(!l.exists() && !s.exists(), "test range must be free");
    std::fs::create_dir_all("/tmp/.X11-unix").ok();
    // pid 2^22 + 1 is above the kernel's default pid_max, so it cannot be alive
    std::fs::write(&l, "4194305\n").unwrap();
    std::fs::write(&s, "").unwrap();
    let x = yamaar_test_x11::xvfb_at(first).expect("Xvfb is installed");
    assert_eq!(
        std::env::var("DISPLAY").unwrap(),
        format!(":{first}"),
        "the stale display must be reused, not skipped"
    );
    drop(x);
    assert!(
        !l.exists() && !s.exists(),
        "no lock or socket may remain after stop"
    );
}
