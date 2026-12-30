//! Resource-aware growth. The project model has NO fixed element-count limits (tracks, sends, effects, clips, notes ...); what
//! bounds a project is the memory of the machine. A command that grows a list first asks the allocator for the room with
//! `try_reserve`, so running out of memory is a refused command ("not enough memory to add ..."), not an abort of the program.
//! (Standard-library allocation elsewhere still aborts on exhaustion: that is Rust's behaviour and is documented in
//! KNOWN_LIMITATIONS.)

/// Makes room for `extra` more items in `v`, or says why that is not possible.
pub fn try_grow<T>(v: &mut Vec<T>, extra: usize, what: &str) -> Result<(), String> {
    v.try_reserve(extra)
        .map_err(|e| format!("Not enough memory to add {what}: {e}."))
}

/// Memory this process can still use, in bytes, or `None` when the system cannot say.
/// * Linux: the smaller of `MemAvailable` (/proc/meminfo) and the room left under the cgroup limit (a container or a service
///   manager can allow much less than the machine has: cgroup v2 `memory.max` - `memory.current`, v1 `limit - usage`).
/// * Windows: `GlobalMemoryStatusEx` available physical memory.
/// * macOS: `sysctl hw.memsize` (installed RAM) halved; macOS has no cheap "available" figure, so this is a deliberately
///   conservative estimate.
///
/// The Windows and macOS branches are small FFI calls written to the documented signatures. Neither has run on its own system:
/// the Windows one is cross-compiled and run under Wine, the macOS one is only type-checked. Elsewhere the callers use the
/// fallback.
pub fn available_memory_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let sys = parse_mem_available(&text)?;
        Some(match cgroup_headroom() {
            Some(c) => sys.min(c),
            None => sys,
        })
    }
    #[cfg(windows)]
    {
        crate::capacity_sys::windows_available()
    }
    #[cfg(target_os = "macos")]
    {
        crate::capacity_sys::macos_estimate()
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        None
    }
}

#[cfg(target_os = "linux")]
fn cgroup_headroom() -> Option<u64> {
    let read = |p: &str| std::fs::read_to_string(p).ok();
    if let (Some(max), Some(cur)) = (
        read("/sys/fs/cgroup/memory.max"),
        read("/sys/fs/cgroup/memory.current"),
    ) {
        return cgroup_room(&max, &cur);
    }
    if let (Some(max), Some(cur)) = (
        read("/sys/fs/cgroup/memory/memory.limit_in_bytes"),
        read("/sys/fs/cgroup/memory/memory.usage_in_bytes"),
    ) {
        return cgroup_room(&max, &cur);
    }
    None
}

/// Room under a cgroup limit: `None` for "max" (no limit) or an absurdly large v1 "unlimited" value (>= 2^60).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn cgroup_room(limit: &str, used: &str) -> Option<u64> {
    let limit = limit.trim();
    if limit == "max" {
        return None;
    }
    let limit: u64 = limit.parse().ok()?;
    if limit >= 1 << 60 {
        return None;
    }
    let used: u64 = used.trim().parse().ok()?;
    Some(limit.saturating_sub(used))
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_mem_available(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with("MemAvailable:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    kb.checked_mul(1024)
}

/// What the undo history may use when the machine's memory is not known (256 MiB).
pub const FALLBACK_HISTORY_BYTES: usize = 256 << 20;
/// The history never gets less than this (so a nearly full machine still has a useful Undo).
pub const MIN_HISTORY_BYTES: usize = 32 << 20;

/// The undo history's budget: one eighth of the available memory (never below `MIN_HISTORY_BYTES`), or the fallback.
/// Undo is therefore bounded by RESOURCES, not by a number of steps.
pub fn history_budget_bytes() -> usize {
    match available_memory_bytes() {
        Some(b) => ((b / 8) as usize).max(MIN_HISTORY_BYTES),
        None => FALLBACK_HISTORY_BYTES,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meminfo_is_parsed_and_the_budget_is_sane() {
        assert_eq!(
            parse_mem_available("MemTotal: 10 kB\nMemAvailable:    2048 kB\n"),
            Some(2048 * 1024)
        );
        assert_eq!(parse_mem_available("nothing here"), None);
        let b = history_budget_bytes();
        assert!(b >= MIN_HISTORY_BYTES, "{b}");
    }

    #[test]
    fn a_cgroup_limit_caps_what_is_available() {
        assert_eq!(cgroup_room("max\n", "123\n"), None);
        assert_eq!(cgroup_room("1000\n", "400\n"), Some(600));
        assert_eq!(
            cgroup_room("1000", "5000"),
            Some(0),
            "over the limit: nothing left"
        );
        assert_eq!(
            cgroup_room("9223372036854771712", "1"),
            None,
            "cgroup v1 'unlimited'"
        );
        assert_eq!(cgroup_room("garbage", "1"), None);
    }

    #[test]
    fn the_windows_structure_has_the_documented_size() {
        assert_eq!(
            std::mem::size_of::<crate::capacity_sys::MemoryStatusEx>(),
            64
        );
    }

    #[test]
    fn available_memory_is_known_on_linux_and_never_exceeds_the_cgroup_room() {
        #[cfg(target_os = "linux")]
        {
            let a = available_memory_bytes().expect("linux can say");
            if let Some(c) = cgroup_headroom() {
                assert!(a <= c);
            }
        }
    }

    /// The program and its tests ask from several threads at once: every one gets a real answer. (Under Wine a second
    /// caller used to be told "0 bytes", and the undo history shrank to its smallest size.)
    #[test]
    fn threads_that_ask_at_once_all_get_a_real_answer() {
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    start.wait();
                    let b = available_memory_bytes();
                    if cfg!(any(target_os = "linux", windows, target_os = "macos")) {
                        assert!(b.is_some_and(|b| b > 0), "{b:?}");
                    }
                });
            }
        });
    }

    #[test]
    fn growing_a_vec_makes_room() {
        let mut v: Vec<u8> = Vec::new();
        try_grow(&mut v, 1000, "bytes").unwrap();
        assert!(v.capacity() >= 1000);
    }

    #[test]
    fn an_impossible_request_is_an_error_not_an_abort() {
        let mut v: Vec<u64> = Vec::new();
        let e = try_grow(&mut v, usize::MAX / 8, "tracks").unwrap_err();
        assert!(e.starts_with("Not enough memory to add tracks"), "{e}");
        assert!(v.is_empty());
    }
}
