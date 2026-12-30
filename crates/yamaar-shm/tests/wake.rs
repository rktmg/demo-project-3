//! Waking across a process boundary, as the application and a plug-in worker do it: the other process is this test program
//! again. On macOS 14.4 and later this is what shows that the system's shared futex works; on older ones both sides poll,
//! which passes too, so the line the test prints says how long a wake took.
use std::process::Command;
use std::sync::atomic::Ordering::*;
use std::time::{Duration, Instant};
use yamaar_shm::Mapping;

const BELL: usize = 0;
const ANSWER: usize = 4;
const ROUNDS: u32 = 200;
/// Far longer than a wake takes, so a lost one shows.
const LONG: Duration = Duration::from_millis(500);
const NAME: &str = "YAMAAR_SHM_WAKE_CHILD";

/// Not a test of its own: the other process.
#[test]
fn child() {
    let Some(name) = std::env::var_os(NAME) else {
        return;
    };
    let m = Mapping::open(name.as_ref()).unwrap();
    m.prepare_wait(BELL);
    m.prepare_wait(ANSWER);
    let end = Instant::now() + Duration::from_secs(30);
    for i in 0..=ROUNDS {
        while m.u32_at(BELL).load(Acquire) == i && Instant::now() < end {
            m.futex_wait(BELL, i, LONG);
        }
        m.u32_at(ANSWER).store(i + 1, Release);
        m.futex_wake(ANSWER);
    }
}

#[test]
fn a_sleeper_in_another_process_is_woken_at_once() {
    let path = std::env::temp_dir().join(format!("yamaar-shm-wake-{}", std::process::id()));
    let m = Mapping::create(&path, 16 << 10).unwrap();
    m.prepare_wait(BELL);
    m.prepare_wait(ANSWER);
    let mut c = Command::new(std::env::current_exe().unwrap())
        .args(["child", "--exact", "--test-threads=1"])
        .env(NAME, m.path())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut took = Vec::new();
    for i in 0..=ROUNDS {
        if i % 20 == 0 {
            std::thread::sleep(Duration::from_millis(5)); // surely asleep now
        }
        let t = Instant::now();
        m.u32_at(BELL).store(i + 1, Release);
        m.futex_wake(BELL);
        while m.u32_at(ANSWER).load(Acquire) == i {
            assert!(t.elapsed() < Duration::from_secs(20), "no answer");
            m.futex_wait(ANSWER, i, LONG);
        }
        if i > 0 {
            took.push(t.elapsed()); // the first waits for the process to start
        }
    }
    assert!(c.wait().unwrap().success());
    took.sort();
    println!(
        "there and back: median {:?}, longest {:?}",
        took[took.len() / 2],
        took[took.len() - 1]
    );
    // a lost wake would cost LONG every time; a machine that is busy may take a while now and then
    assert!(took[took.len() / 2] < LONG / 10, "{took:?}");
}
