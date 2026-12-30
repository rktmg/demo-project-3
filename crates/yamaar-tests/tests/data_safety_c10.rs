//! Campaign 10, Phase 6: no silent data loss on disk. Every project version 1..=22 is covered by a real or synthetic file that reads,
//! migrates without loss and rewrites stably; every real fixture survives corruption of the main file (the damaged bytes are kept
//! exactly, the backup restores the last good project, and with no backup the error says where the damaged copy is); unknown fields
//! survive; an upgrade keeps the original bytes in a verified backup. AUTOMATED, Linux (files on a temp dir).
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use yamaar_project::migrate::{self, Inventory};
use yamaar_project::store::{load_project, save_project, LoadNote};
use yamaar_project::{read_project_bytes, read_project_str, write_project_string};

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/projects")
}

fn real() -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<_> = fs::read_dir(fixture_dir())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "yamaarproject"))
        .filter(|p| {
            !p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("invalid_")
        })
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read(&p).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

fn synthetic(v: i64) -> String {
    if v <= 2 {
        return format!(
            r#"{{"format":"YamAarStudioProject","version":{v},"id":"o{v}","name":"Old","audioClips":[{{"id":1,"file":"x.wav"}}],"futureKey":{{"keep":[1,2,3]}}}}"#
        );
    }
    format!(
        r#"{{"format":"YamAarStudioProject","version":{v},"id":"g{v}","name":"Golden {v}","futureKey":{{"keep":[1,2,3]}},
"tracks":[{{"id":1,"name":"A","type":"audio"}},{{"id":2,"name":"B","type":"midi"}},{{"id":10,"name":"Master","type":"master"}}],
"clips":[{{"id":10,"trackId":1,"type":"audio","assetId":"a","start":0,"length":4}},{{"id":11,"trackId":2,"type":"midi","start":4,"length":4}}]}}"#
    )
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-c10-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn version_of(bytes: &[u8]) -> i64 {
    read_project_bytes(bytes).unwrap().version
}

#[test]
fn every_version_from_1_to_22_is_covered_reads_migrates_without_loss_and_rewrites_stably() {
    let mut covered: BTreeSet<i64> = BTreeSet::new();
    let mut real_versions: BTreeSet<i64> = BTreeSet::new();
    for (name, bytes) in real() {
        let v = version_of(&bytes);
        real_versions.insert(v);
        covered.insert(v);
        check(&name, std::str::from_utf8(&bytes).unwrap());
    }
    for v in 1..=22 {
        if !covered.contains(&v) {
            check(&format!("synthetic v{v}"), &synthetic(v));
            covered.insert(v);
        }
    }
    assert_eq!(covered, (1..=22).collect::<BTreeSet<i64>>());
    eprintln!("versions with a REAL file written by the original app: {real_versions:?}; the rest synthetic");
}

fn check(name: &str, text: &str) {
    let p = read_project_str(text).unwrap_or_else(|e| panic!("{name}: {e}"));
    let (m, _) = migrate::migrate(&p).unwrap_or_else(|e| panic!("{name}: {e}"));
    let lost = Inventory::of(&p).lost_in(&Inventory::of(&m));
    assert!(lost.is_empty(), "{name}: migration lost {lost:?}");
    let once = write_project_string(&m);
    let again = write_project_string(&read_project_str(&once).unwrap());
    assert_eq!(once, again, "{name}: not stable over a save/load cycle");
    assert!(
        once.contains("futureKey") || !text.contains("futureKey"),
        "{name}: an unknown field was dropped"
    );
}

fn damage(kind: usize, good: &[u8]) -> Vec<u8> {
    match kind {
        0 => good[..good.len() / 2].to_vec(),
        1 => Vec::new(),
        2 => (0..good.len().max(64))
            .map(|i| (i * 31 % 251) as u8)
            .collect(),
        3 => {
            let mut v = good.to_vec();
            let n = v.len();
            for i in (0..n).step_by((n / 7).max(1)) {
                v[i] ^= 0xff;
            }
            v
        }
        _ => {
            let mut v = good.to_vec();
            v.extend(std::iter::repeat_n(b'[', 200_000)); // a hostile nesting tail
            v
        }
    }
}

#[test]
fn a_damaged_main_file_is_kept_byte_exact_and_the_backup_restores_the_last_good_project() {
    let dir = tmp("damage");
    for (name, bytes) in real() {
        let good = read_project_bytes(&bytes).unwrap();
        let path = dir.join(&name);
        save_project(&path, &good).unwrap();
        save_project(&path, &good).unwrap(); // the second save creates the .bak
        assert!(
            Path::new(&format!("{}.bak", path.display())).exists(),
            "{name}"
        );
        for kind in 0..5 {
            let bad = damage(kind, &fs::read(&path).unwrap());
            if read_project_bytes(&bad).is_ok() {
                continue; // that damage happened to leave a valid project: nothing to recover from
            }
            fs::write(&path, &bad).unwrap();
            let stamp = format!("s{kind}");
            let loaded =
                load_project(&path, &stamp).unwrap_or_else(|e| panic!("{name}/{kind}: {e}"));
            let Some(LoadNote::RecoveredFromBackup { damaged_copy }) = loaded.note else {
                panic!("{name}/{kind}: no recovery note");
            };
            assert_eq!(
                fs::read(&damaged_copy).unwrap(),
                bad,
                "{name}/{kind}: the damaged bytes were not kept exactly"
            );
            assert_eq!(
                write_project_string(&loaded.project),
                write_project_string(&good),
                "{name}/{kind}"
            );
            // and the restored main file is a valid project again
            assert!(read_project_bytes(&fs::read(&path).unwrap()).is_ok());
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn with_no_backup_a_damaged_file_is_never_deleted_and_the_error_says_where_it_is() {
    let dir = tmp("nobackup");
    let (name, bytes) = real().remove(0);
    let path = dir.join(&name);
    let bad = damage(0, &bytes);
    fs::write(&path, &bad).unwrap();
    let e = load_project(&path, "x").err().expect("must fail");
    let msg = e.to_string();
    assert!(
        msg.contains("damaged") && msg.contains(".damaged-x"),
        "{msg}"
    );
    assert_eq!(
        fs::read(format!("{}.damaged-x", path.display())).unwrap(),
        bad
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_upgrade_keeps_the_original_bytes_in_a_verified_backup_and_loses_nothing() {
    let dir = tmp("upgrade");
    let mut upgraded = 0;
    for (name, bytes) in real() {
        let path = dir.join(&name);
        fs::write(&path, &bytes).unwrap();
        let p = read_project_bytes(&bytes).unwrap();
        if !migrate::needs_upgrade_confirmation(&p) {
            continue;
        }
        let up = migrate::save_upgraded(&path, &p).unwrap_or_else(|e| panic!("{name}: {e}"));
        let bak = up.backup.expect("a backup of the original");
        assert_eq!(
            fs::read(&bak).unwrap(),
            bytes,
            "{name}: the backup is not the original"
        );
        let now = read_project_bytes(&fs::read(&path).unwrap()).unwrap();
        assert!(
            Inventory::of(&p).lost_in(&Inventory::of(&now)).is_empty(),
            "{name}"
        );
        upgraded += 1;
    }
    assert!(upgraded >= 30, "only {upgraded} fixtures needed an upgrade");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_original_apps_invalid_fixture_is_refused_cleanly_and_never_modified() {
    let mut n = 0;
    for e in fs::read_dir(fixture_dir()).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("invalid_") {
            let bytes = fs::read(e.path()).unwrap();
            assert!(
                read_project_bytes(&bytes).is_err(),
                "{name} must be refused"
            );
            let dir = tmp("invalid");
            let path = dir.join(&name);
            fs::write(&path, &bytes).unwrap();
            assert!(load_project(&path, "i").is_err());
            assert_eq!(
                fs::read(format!("{}.damaged-i", path.display())).unwrap(),
                bytes
            );
            let _ = fs::remove_dir_all(&dir);
            n += 1;
        }
    }
    assert!(n >= 1);
}
