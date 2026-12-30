//! CP09c: the saved scan list - survives a restart, survives damage, and is replaced atomically (a reader never sees half a file).
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use yamaar_plugin_sandbox::protocol::ClassRecord;
use yamaar_plugin_sandbox::store::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-store-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn class(n: usize) -> StoredClass {
    StoredClass {
        record: ClassRecord {
            name: format!("Plug \"{n}\" \\ ünï ✓ 日本"),
            vendor: "V".into(),
            version: "1.0".into(),
            sub_categories: "Instrument|Synth".into(),
            uid: format!("{n:032x}"),
            is_instrument: true,
        },
        validation: if n.is_multiple_of(2) {
            "passed".into()
        } else {
            String::new()
        },
    }
}

fn entry(i: usize, tag: &str, classes: usize) -> Entry {
    Entry {
        path: format!("/plugins/p{i}.vst3"),
        fingerprint: Fingerprint {
            files: 3,
            bytes: 1000 + i as u64,
            newest_ms: 1_700_000_000_000 + i as u64,
        },
        tag: tag.into(),
        detail: if tag == TAG_OK {
            String::new()
        } else {
            format!("detail {i} \"quoted\"\nsecond line")
        },
        attempts: 1 + i as u32,
        in_use: false,
        classes: (0..classes).map(class).collect(),
    }
}

fn sample(n: usize) -> Store {
    let mut s = Store::default();
    for i in 0..n {
        s.upsert(entry(
            i,
            if i % 3 == 0 { TAG_OK } else { TAG_CRASHED },
            i % 4,
        ));
    }
    s
}

#[test]
fn a_saved_list_comes_back_after_a_restart() {
    let d = dir("restart");
    let s = sample(12);
    s.save(&d).unwrap();
    let (back, note) = Store::load(&d);
    assert_eq!(note, None);
    assert_eq!(back, s);
    assert_eq!(back.suspects().count(), 8);
    // saving again replaces, never duplicates
    back.save(&d).unwrap();
    assert_eq!(Store::load(&d).0, s);
}

#[test]
fn nothing_saved_yet_is_an_empty_list_without_complaint() {
    let d = dir("fresh");
    let (s, note) = Store::load(&d);
    assert!(s.entries.is_empty());
    assert_eq!(note, None);
    let (s, note) = Store::load(&d.join("no-such-folder"));
    assert!(s.entries.is_empty());
    assert_eq!(note, None);
}

#[test]
fn a_truncated_file_never_panics_and_never_gives_a_partial_list() {
    let d = dir("truncated");
    let full = sample(6).to_json();
    let bytes = full.as_bytes();
    let mut empties = 0;
    for cut in (0..bytes.len()).step_by(7).chain([bytes.len() - 1]) {
        std::fs::write(d.join(FILE_NAME), &bytes[..cut]).unwrap();
        let (s, note) = Store::load(&d);
        assert!(
            s.entries.is_empty(),
            "cut at {cut}: a damaged file gave {} entries",
            s.entries.len()
        );
        if cut > 0 {
            assert!(note.is_some(), "cut at {cut}: no note");
        }
        empties += 1;
        let _ = std::fs::remove_file(d.join(format!("{FILE_NAME}.unreadable")));
    }
    assert!(empties > 10);
}

#[test]
fn damaged_files_are_set_aside_not_deleted_and_the_next_save_works() {
    let d = dir("corrupt");
    let junk: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"\xff\xfe\x00garbage".to_vec(),
        b"{\"format\":\"something-else\",\"version\":1,\"bundles\":[]}".to_vec(),
        b"{\"format\":\"yamaar-plugin-scan\",\"version\":999,\"bundles\":[]}".to_vec(),
        b"{\"format\":\"yamaar-plugin-scan\",\"version\":1}".to_vec(),
        b"[1,2,3]".to_vec(),
        b"null".to_vec(),
        (0..3000u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
            .collect(),
    ];
    for (i, j) in junk.iter().enumerate() {
        std::fs::write(d.join(FILE_NAME), j).unwrap();
        let (s, _note) = Store::load(&d);
        assert!(s.entries.is_empty(), "junk {i}");
        if !j.is_empty() {
            assert!(
                d.join(format!("{FILE_NAME}.unreadable")).exists(),
                "junk {i}: kept for inspection"
            );
        }
        sample(2).save(&d).unwrap();
        assert_eq!(
            Store::load(&d).0,
            sample(2),
            "junk {i}: a good save after damage"
        );
    }
}

#[test]
fn a_nesting_bomb_and_a_huge_file_are_refused_without_a_crash() {
    let d = dir("bombs");
    std::fs::write(d.join(FILE_NAME), "[".repeat(200_000)).unwrap();
    let (s, note) = Store::load(&d);
    assert!(s.entries.is_empty() && note.is_some());
    let big = std::fs::File::create(d.join(FILE_NAME)).unwrap();
    big.set_len(MAX_FILE_BYTES + 1).unwrap();
    drop(big);
    let (s, note) = Store::load(&d);
    assert!(s.entries.is_empty() && note.is_some());
}

#[test]
fn entries_with_unknown_tags_are_skipped_the_rest_kept() {
    let good = sample(3);
    let text = good.to_json().replacen("\"crashed\"", "\"exploded\"", 1);
    let (s, skipped) = Store::from_json(&text).unwrap();
    assert_eq!(skipped, 1);
    assert_eq!(s.entries.len(), 2);
}

#[test]
fn saving_leaves_no_temporary_file_and_fails_cleanly_when_it_cannot() {
    let d = dir("clean");
    for i in 0..5 {
        sample(3 + i).save(&d).unwrap();
    }
    let names: Vec<String> = std::fs::read_dir(&d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec![FILE_NAME.to_string()], "{names:?}");
    // the "folder" is a file: an error, not a panic
    let f = d.join("not-a-folder");
    std::fs::write(&f, b"x").unwrap();
    assert!(sample(1).save(&f).is_err());
}

#[test]
fn a_reader_never_sees_a_half_written_file_while_the_list_is_replaced() {
    let d = dir("atomic");
    let a = sample(3);
    let b = sample(60); // much bigger: a partial write would be easy to see
    a.save(&d).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let (d, stop, a, b) = (d.clone(), stop.clone(), a.clone(), b.clone());
            std::thread::spawn(move || {
                let mut loads = 0u32;
                while !stop.load(Ordering::Relaxed) {
                    let (s, note) = Store::load(&d);
                    assert_eq!(note, None, "a reader met a damaged file");
                    assert!(
                        s == a || s == b,
                        "a reader saw neither the old nor the new list ({} entries)",
                        s.entries.len()
                    );
                    loads += 1;
                    // Windows replaces no file while it is open; real readers leave gaps
                    if cfg!(windows) {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                }
                loads
            })
        })
        .collect();
    for i in 0..300 {
        if i % 2 == 0 { &b } else { &a }.save(&d).unwrap();
    }
    stop.store(true, Ordering::Relaxed);
    let total: u32 = readers.into_iter().map(|h| h.join().unwrap()).sum();
    assert!(
        total > 30,
        "the readers really ran against the writer ({total} loads)"
    );
}

#[test]
fn the_fingerprint_follows_the_files() {
    let d = dir("fp");
    let b = d.join("x.vst3");
    std::fs::create_dir_all(b.join("Contents")).unwrap();
    std::fs::write(b.join("Contents/a.so"), b"one").unwrap();
    let f1 = fingerprint(&b).unwrap();
    assert_eq!(f1, fingerprint(&b).unwrap(), "stable when nothing changes");
    std::fs::write(b.join("Contents/b.txt"), b"x").unwrap();
    let f2 = fingerprint(&b).unwrap();
    assert_ne!(f1, f2, "a new file");
    std::fs::write(b.join("Contents/a.so"), b"three").unwrap();
    assert_ne!(f2, fingerprint(&b).unwrap(), "a resized file");
    assert!(fingerprint(&d.join("missing.vst3")).is_none());
}
