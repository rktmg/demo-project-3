//! CP09p: a plug-in state larger than the shared-memory blob (1 MiB) moves between the application and the worker in chunks,
//! both ways. The fixture Synth keeps a 2.5 MiB state of a known pattern while `YAMAAR_TEST_BIG_STATE` is set; the worker
//! inherits the variable. This file runs in its own process so that no other test sees the variable.
mod common;
use common::*;
use std::time::Duration;
use yamaar_plugin_engine::{PluginProcessor, RemoteProcessor, RemoteSettings};
use yamaar_shm::link::BLOB_BYTES;

fn remote(name: &str) -> RemoteProcessor {
    let b = bundle(&test_dir(&format!("{name}-b")), "Fixture");
    let mut s = RemoteSettings::new(worker(), b, *b"YamAarTestSynth1", FS, 1024);
    s.command_timeout = Duration::from_secs(10);
    RemoteProcessor::create(s, "Synth", true).unwrap()
}

#[test]
fn a_state_larger_than_the_shared_memory_blob_round_trips_in_chunks() {
    std::env::set_var("YAMAAR_TEST_BIG_STATE", "1");
    let mut a = remote("bigstate-a");
    let state = a.save_state().expect("the big state is saved in chunks");
    let bytes = state.to_bytes();
    assert!(
        bytes.len() > 2 * BLOB_BYTES,
        "the state is larger than two blobs: {} bytes",
        bytes.len()
    );
    // into a second worker: the plug-in checks every byte of its pattern, so a lost or reordered chunk is refused
    let mut b = remote("bigstate-b");
    b.load_state(&state)
        .expect("the worker reassembled the state and the plug-in accepted it");
    let again = b.save_state().unwrap();
    assert_eq!(again.to_bytes(), bytes, "the state came back unchanged");
    // a damaged state is refused by the plug-in, not silently accepted
    let mut bad = bytes.clone();
    let n = bad.len();
    bad[n - 100] ^= 0xff;
    let damaged = yamaar_plugin_host::state::PluginState::from_bytes(&bad);
    if let Ok(d) = damaged {
        assert!(
            b.load_state(&d).is_err(),
            "a state with a changed byte must be refused"
        );
    }
}
