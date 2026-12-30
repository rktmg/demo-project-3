//! Campaign 9: a source audit of what the real-time callbacks are allowed to do about locks. This is NOT a measurement of
//! blocking (std has no tool for that); it is a guard that fails when someone puts a blocking `lock()` / `Condvar` into the
//! code the audio callback runs. Where a callback needs shared state it may only `try_lock` (and then skip, never wait).

use std::path::PathBuf;

fn src(rel: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The text of the `{ ... }` block that starts at the first `{` after `header` (brace matching; strings and comments in the
/// audited files contain no unbalanced braces).
fn block_after(text: &str, header: &str) -> String {
    let i = text
        .find(header)
        .unwrap_or_else(|| panic!("{header} not found"));
    let open = i + text[i..].find('{').unwrap();
    let mut depth = 0usize;
    for (k, ch) in text[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return text[open..open + k + 1].to_string();
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced block after {header}");
}

fn code_lines(block: &str) -> Vec<(usize, &str)> {
    block
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim_start().starts_with("//"))
        .collect()
}

#[test]
fn the_live_engine_callback_never_takes_a_blocking_lock() {
    let live = src("yamaar-audio-io/src/live.rs");
    let cb = block_after(&live, "impl AudioCallback for LiveEngine");
    for (n, l) in code_lines(&cb) {
        assert!(
            !l.contains(".lock()") && !l.contains("Condvar") && !l.contains(".wait("),
            "live.rs callback line {n} may block: {l}"
        );
    }
    assert!(
        cb.contains("try_lock"),
        "the callback is expected to try_lock the swap slot"
    );
}

/// The callback hands the swap slot it has `try_lock`ed to this method: it must not lock anything itself.
#[test]
fn what_the_callback_does_with_a_new_renderer_never_locks() {
    let live = src("yamaar-audio-io/src/live.rs");
    let body = block_after(&live, "fn take_renderer");
    for (n, l) in code_lines(&body) {
        assert!(
            !l.contains("lock()") && !l.contains("Condvar") && !l.contains(".wait("),
            "live.rs take_renderer line {n} may block: {l}"
        );
    }
}

#[test]
fn the_hosted_plugin_effect_on_the_audio_thread_only_try_locks() {
    let fx = src("yamaar-plugin-engine/src/effect.rs");
    for (n, l) in code_lines(&fx) {
        assert!(
            !l.contains(".lock()"),
            "effect.rs line {n} takes a blocking lock on the audio side: {l}"
        );
    }
    assert!(fx.matches("try_lock").count() >= 3);
}

#[test]
fn the_macos_input_handoff_has_no_lock_and_no_condition_variable_at_all() {
    let h = src("yamaar-audio-io/src/handoff.rs");
    let body = h.split("#[cfg(test)]").next().unwrap();
    for (n, l) in code_lines(body) {
        assert!(
            !l.contains("Mutex") && !l.contains("Condvar") && !l.contains(".lock()"),
            "handoff.rs line {n}: {l}"
        );
    }
}

#[test]
fn the_recorder_feed_and_monitor_ring_callbacks_take_no_blocking_lock() {
    let feed = src("yamaar-app/src/recording_input.rs");
    let cb = block_after(&feed, "impl InputCallback for RecorderFeed");
    for (n, l) in code_lines(&cb) {
        assert!(
            !l.contains(".lock()") && !l.contains("Condvar"),
            "recording_input.rs callback line {n}: {l}"
        );
    }
    let ring = src("yamaar-audio-io/src/monitor_ring.rs");
    let body = ring.split("#[cfg(test)]").next().unwrap();
    for (n, l) in code_lines(body) {
        assert!(
            !l.contains(".lock()") && !l.contains("Condvar"),
            "monitor_ring.rs line {n}: {l}"
        );
    }
}
