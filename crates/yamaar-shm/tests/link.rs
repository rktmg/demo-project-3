use std::sync::atomic::Ordering::*;
use yamaar_shm::link::*;
use yamaar_shm::Mapping;

fn path(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir();
    d.join(format!("yamaar-shm-test-{}-{tag}", std::process::id()))
}
const CFG: Config = Config {
    slots: 4,
    max_frames: 256,
    max_events: 8,
    max_points: 8,
};

#[test]
fn a_second_mapping_sees_what_the_first_wrote() {
    let p = path("a");
    let a = Mapping::create_named(&p, 8192).unwrap();
    let b = Mapping::open(a.path()).unwrap();
    a.u32_at(64).store(0xdead_beef, Release);
    assert_eq!(b.u32_at(64).load(Acquire), 0xdead_beef);
    a.write_f32s(128, &[1.0, -2.5]);
    let mut o = [0.0; 2];
    b.read_f32s(128, &mut o);
    assert_eq!(o, [1.0, -2.5]);
    // an existing file is never reused
    assert!(Mapping::create_named(&p, 4096).is_err());
}

#[test]
#[should_panic(expected = "out of range")]
fn access_past_the_end_panics_instead_of_corrupting() {
    let p = path("b");
    let a = Mapping::create(&p, 4096).unwrap();
    a.u32_at(4096);
}

#[test]
#[should_panic(expected = "unaligned")]
fn unaligned_access_is_refused() {
    let p = path("c");
    let a = Mapping::create(&p, 4096).unwrap();
    a.u64_at(4);
}

#[test]
fn the_file_name_goes_away_with_the_owner() {
    let p = path("d");
    let name = {
        let a = Mapping::create_named(&p, 4096).unwrap();
        assert!(cfg!(windows) || p.exists(), "a file, except on Windows");
        assert!(Mapping::open(a.path()).is_ok());
        a.path().to_path_buf()
    };
    assert!(!p.exists());
    assert!(Mapping::open(&name).is_err());
}

#[test]
fn a_chunk_travels_both_ways_and_hostile_counts_are_clamped() {
    let p = path("e");
    let host = Link::create(&p, CFG).unwrap();
    let worker = Link::open(host.path()).unwrap();
    assert_eq!(worker.config(), CFG);
    let meta = SlotMeta {
        frames: 3,
        playing: true,
        tempo: 127.5,
        position: -9,
        beat: Some(2.25),
        numerator: 3,
        denominator: 8,
        reset: true,
    };
    let (ne, np) = host.write_slot(
        5,
        &meta,
        &[1.0, 2.0, 3.0],
        &[4.0, 5.0, 6.0],
        &[[1, 2, 3, 4]],
        &[(7, 1, 0.25)],
    );
    assert_eq!((ne, np), (1, 1));
    host.publish(5);
    assert_eq!(worker.word(W_HEAD).load(Acquire), 6);
    let (m, ne, np) = worker.read_meta(5);
    assert_eq!((m, ne, np), (meta, 1, 1));
    let (mut l, mut r) = ([0.0; 3], [0.0; 3]);
    worker.read_audio(5, &mut l, &mut r);
    assert_eq!((l, r), ([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]));
    assert_eq!(worker.read_event(5, 0), [1, 2, 3, 4]);
    assert_eq!(worker.read_point(5, 0), (7, 1, 0.25));
    worker.write_audio(5, &[9.0; 3], &[8.0; 3]);
    worker.set_status(5, 1);
    worker.complete(5);
    assert_eq!(host.word(W_DONE).load(Acquire), 6);
    host.read_audio(5, &mut l, &mut r);
    assert_eq!((l, r, host.status(5)), ([9.0; 3], [8.0; 3], 1));
    // a hostile count in the header is clamped to the room that exists
    host.word(W_HEAD).store(0, Relaxed);
    let s = 4096 /*header*/;
    let _ = s;
    let big = host.write_slot(
        6,
        &SlotMeta {
            frames: 1_000_000,
            ..meta
        },
        &[0.0; 256],
        &[0.0; 256],
        &[[0; 4]; 20],
        &[(0, 0, 0.0); 20],
    );
    assert_eq!(big, (8, 8));
    assert_eq!(worker.read_meta(6).0.frames, 256);
}

#[test]
fn open_rejects_a_file_that_is_not_a_link() {
    let p = path("f");
    let _m = Mapping::create(&p, 1 << 16).unwrap();
    assert!(Link::open(_m.path()).is_err());
}

#[test]
fn edits_and_blob() {
    let p = path("g");
    let host = Link::create(&p, CFG).unwrap();
    let worker = Link::open(host.path()).unwrap();
    assert!(host.pop_edit().is_none());
    for i in 0..EDIT_RECORDS as u32 {
        assert!(worker.push_edit(i, i as f64));
    }
    assert!(!worker.push_edit(999, 0.0), "a full ring refuses");
    assert_eq!(host.pop_edit(), Some((0, 0.0)));
    assert!(worker.push_edit(999, 1.0));
    let mut n = 1;
    while host.pop_edit().is_some() {
        n += 1;
    }
    assert_eq!(n, EDIT_RECORDS + 1);
    assert!(worker.write_blob(b"hello"));
    assert_eq!(host.read_blob(), b"hello");
    assert!(!worker.write_blob(&vec![0u8; BLOB_BYTES + 1]));
}

#[cfg(all(unix, target_os = "linux"))]
#[test]
fn the_default_block_is_an_anonymous_sealed_file_that_a_peer_can_open_and_cannot_resize() {
    let p = path("sealed");
    let a = Mapping::create(&p, 8192).unwrap();
    assert!(!p.exists(), "no file is left in the shared directory");
    assert!(a.path().starts_with("/proc/"), "{:?}", a.path());
    let b = Mapping::open(a.path()).unwrap();
    assert_eq!(b.len(), 8192);
    a.u32_at(8).store(7, Release);
    assert_eq!(b.u32_at(8).load(Acquire), 7);
    let f = std::fs::OpenOptions::new()
        .write(true)
        .open(a.path())
        .unwrap();
    assert!(f.set_len(0).is_err(), "shrinking is sealed");
    assert!(f.set_len(1 << 20).is_err(), "growing is sealed");
    drop(b);
    drop(a);
}

#[test]
fn the_u32_words_and_the_u64_words_do_not_overlap() {
    // Every `W_*` word is a u32 at `w * 4`; the heartbeats are u64 at their byte offsets. They shared bytes 128..136 once,
    // so the worker's heartbeat wrote over the side-chain channel count it had just reported.
    let words = [
        W_MAGIC,
        W_VERSION,
        W_SLOTS,
        W_FRAMES,
        W_EVENTS,
        W_POINTS,
        W_STATE,
        W_STOP,
        W_HEAD,
        W_DONE,
        W_LATENCY,
        W_TAIL,
        W_SOUNDING,
        W_PROBLEMS,
        W_DROPPED,
        W_UNMAPPED,
        W_CMD,
        W_CMD_SEQ,
        W_ACK_SEQ,
        W_RESULT,
        W_BLOB_LEN,
        W_PID,
        W_RESTART,
        W_CMD_ARG,
        W_EDIT_HEAD,
        W_EDIT_TAIL,
        W_EDITOR,
        W_BLOB_TOTAL,
        W_OUT_DROPPED,
        W_BELL,
        W_WAITING,
        W_KEY_CHANNELS,
        W_KEY_CAPABLE,
        W_WORKER_BUILD,
        W_WORKER_BUILD + 1,
        W_HOST_BUILD,
        W_HOST_BUILD + 1,
        W_FLUSHES,
    ];
    for w in words {
        assert!(w < WORDS_END, "word {w} is past the u32 header");
        let (from, to) = (w * 4, w * 4 + 4);
        for (name, at) in [("worker beat", B_WORKER_BEAT), ("host beat", B_HOST_BEAT)] {
            assert!(
                to <= at || from >= at + 8,
                "word {w} (bytes {from}..{to}) overlaps the {name} (bytes {at}..{})",
                at + 8
            );
        }
    }
    assert_ne!(B_WORKER_BEAT, B_HOST_BEAT);
    let unique: std::collections::BTreeSet<_> = words.iter().collect();
    assert_eq!(unique.len(), words.len(), "two names for one word");
}

#[test]
fn a_heartbeat_does_not_overwrite_what_the_worker_reported() {
    let p = path("beat-vs-words");
    let l = Link::create(&p, CFG).unwrap();
    l.word(W_KEY_CHANNELS).store(2, Release);
    l.word(W_KEY_CAPABLE).store(1, Release);
    l.set_build(W_WORKER_BUILD, 0x1234_5678_9abc_def0);
    l.set_build(W_HOST_BUILD, 77);
    for beat in 1..=50u64 {
        l.worker_beat().store(beat, Release);
        l.host_beat().fetch_add(1, Relaxed);
    }
    assert_eq!(l.word(W_KEY_CHANNELS).load(Acquire), 2);
    assert_eq!(l.word(W_KEY_CAPABLE).load(Acquire), 1);
    assert_eq!(l.build(W_WORKER_BUILD), 0x1234_5678_9abc_def0);
    assert_eq!(l.build(W_HOST_BUILD), 77);
    assert_eq!(l.worker_beat().load(Acquire), 50);
}
