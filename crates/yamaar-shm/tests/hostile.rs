//! A shared-memory block is written by ANOTHER process (the plug-in worker), so every word in it is untrusted. These tests damage
//! the header words one at a time with hostile values and use every reader on whatever `Link::open` accepts: nothing may panic,
//! index out of its block, or allocate without bound. (Deterministic; the worker and host are the same code, so this checks the
//! host's side against a worker that lies, and the worker's side against a host that lies.)

use std::sync::atomic::Ordering::Relaxed;
use yamaar_shm::link::*;
use yamaar_shm::Mapping;

const CFG: Config = Config {
    slots: 4,
    max_frames: 128,
    max_events: 8,
    max_points: 8,
};

fn path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("yamaar-shm-hostile-{}-{tag}", std::process::id()))
}

/// Uses every reader and writer of an opened link with hostile arguments.
fn exercise(l: &Link) {
    let c = l.config();
    let n = c.max_frames as usize;
    let (mut a, mut b) = (vec![0.0f32; n], vec![0.0f32; n]);
    for seq in [0u32, 1, 7, u32::MAX, u32::MAX - 1, 1 << 31] {
        let (meta, ne, np) = l.read_meta(seq);
        assert!(meta.frames <= c.max_frames);
        assert!(ne <= c.max_events as usize && np <= c.max_points as usize);
        l.read_audio(seq, &mut a, &mut b);
        l.write_audio(seq, &a, &b);
        for i in [0usize, 1, 7, usize::MAX, usize::MAX - 1] {
            let _ = l.read_event(seq, i);
            let _ = l.read_point(seq, i);
            let _ = l.read_out_event(seq, i);
        }
        let _ = l.out_event_count(seq);
        let _ = l.write_out_events(seq, &[[1, 2, 3, 4]; 1000]);
        let _ = l.status(seq);
        l.set_status(seq, u32::MAX);
        l.complete(seq);
        let _ = l.read_key(seq, &mut a, &mut b);
        l.write_key(seq, &a, &b);
    }
    for _ in 0..600 {
        if l.pop_edit().is_none() {
            break;
        }
    }
    let _ = l.push_edit(u32::MAX, f64::NAN);
    let blob = l.read_blob();
    assert!(blob.len() <= BLOB_BYTES);
    assert!(!l.write_blob(&vec![0u8; BLOB_BYTES + 1]));
    let _ = l.write_blob(&[1, 2, 3]);
    let _ = l.worker_beat().load(Relaxed);
    let _ = l.host_beat().load(Relaxed);
    l.ring_bell();
    l.wait_bell(0, std::time::Duration::from_millis(0));
    l.wait_word(W_CMD, u32::MAX, std::time::Duration::from_millis(0));
    l.wake_word(W_CMD);
}

#[test]
fn a_header_word_gone_bad_is_refused_or_survived_and_never_panics() {
    let good = path("good");
    let owner = Link::create(&good, CFG).unwrap();
    let hostile = [
        0u32,
        1,
        2,
        63,
        64,
        65,
        4096,
        4097,
        65535,
        65536,
        65537,
        1 << 20,
        0x7fff_ffff,
        0x8000_0000,
        u32::MAX,
    ];
    let block = Mapping::open(owner.path()).unwrap();
    let mut bytes = vec![0u8; block.len()];
    block.read_bytes(0, &mut bytes);
    let mut opened = 0;
    let mut refused = 0;
    for word in 0..64usize {
        for (k, v) in hostile.iter().enumerate() {
            let copy = path(&format!("w{word}-{k}"));
            // a block of its own with the same bytes (on Windows a block is no file that could be copied)
            let m = Mapping::create_named(&copy, bytes.len()).unwrap();
            m.write_bytes(0, &bytes);
            m.u32_at(word * 4).store(*v, Relaxed);
            match Link::open(m.path()) {
                Ok(l) => {
                    opened += 1;
                    exercise(&l);
                }
                Err(_) => refused += 1,
            }
        }
    }
    let _ = std::fs::remove_file(&good);
    assert!(refused > 0, "damaged geometry words are refused");
    assert!(opened > 0, "damaged state words are survived");
}

#[test]
fn a_link_with_no_event_or_point_room_can_still_be_read() {
    let p = path("zero");
    let l = Link::create(
        &p,
        Config {
            slots: 1,
            max_frames: 1,
            max_events: 0,
            max_points: 0,
        },
    )
    .unwrap();
    exercise(&l);
    let _ = std::fs::remove_file(&p);
}

#[test]
fn every_geometry_that_could_overflow_is_refused_before_anything_is_mapped() {
    for cfg in [
        Config {
            slots: 0,
            max_frames: 1,
            max_events: 0,
            max_points: 0,
        },
        Config {
            slots: 65,
            max_frames: 1,
            max_events: 0,
            max_points: 0,
        },
        Config {
            slots: u32::MAX,
            max_frames: u32::MAX,
            max_events: u32::MAX,
            max_points: u32::MAX,
        },
        Config {
            slots: 1,
            max_frames: 0,
            max_events: 0,
            max_points: 0,
        },
        Config {
            slots: 1,
            max_frames: (1 << 16) + 1,
            max_events: 0,
            max_points: 0,
        },
        Config {
            slots: 1,
            max_frames: 1,
            max_events: 4097,
            max_points: 0,
        },
        Config {
            slots: 1,
            max_frames: 1,
            max_events: 0,
            max_points: 4097,
        },
    ] {
        let p = path("geo");
        assert!(Link::create(&p, cfg).is_err(), "{cfg:?}");
        assert!(!p.exists(), "nothing was created for {cfg:?}");
    }
}
