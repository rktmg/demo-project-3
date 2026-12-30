//! The one source of truth for "do this application and this worker belong together".
//!
//! [`WORKER_BUILD_ID`] is computed by `build.rs` from the worker's sources. The application compares it with what a worker
//! reports in its hello (scanning, and the check at start-up) and in the shared audio block (hosting and rendering), and the
//! worker compares it with what the application wrote there before it loads any plug-in. The protocol and link versions stay
//! as they are: they say whether the two can talk at all, this says whether they are from the same build.

const fn parse(text: &str) -> u64 {
    let (b, mut i, mut n) = (text.as_bytes(), 0, 0u64);
    while i < b.len() {
        n = n * 10 + (b[i] - b'0') as u64;
        i += 1;
    }
    n
}

/// Identifies the worker sources this program was built from. Never 0 (0 = "not reported").
pub const WORKER_BUILD_ID: u64 = parse(env!("YAMAAR_WORKER_BUILD_ID"));

/// How to put a mismatch right; part of every message about one.
pub const BUILD_BOTH: &str =
    "Build both together: cargo build --release -p yamaar-app -p yamaar-plugin-worker";

/// What a worker of another build is told apart by, for messages.
pub fn mismatch(reported: u64) -> String {
    let theirs = match reported {
        0 => "an unknown build".to_string(),
        n => format!("build {n:016x}"),
    };
    format!("it is from another build ({theirs}; this program needs build {WORKER_BUILD_ID:016x})")
}
