//! P2: v21 migration against real legacy files (the 36 fixtures of `fixtures/projects`, versions 3-13 written by the original app) and
//! synthetic golden files for every other version (1, 2, 14-20). Every readable file must migrate with no loss, differ from its
//! own v-N rewrite only in the `version` line, stay stable over repeated save/load cycles, and be backed up before an upgrade save.

use std::fs;
use std::path::{Path, PathBuf};
use yamaar_project::migrate::{self, Inventory, TARGET_VERSION};
use yamaar_project::{read_project_str, write_project_string};

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/projects")
}

fn real_fixtures() -> Vec<(String, String)> {
    let mut v = Vec::new();
    for e in fs::read_dir(fixture_dir()).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "yamaarproject") {
            v.push((
                p.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read_to_string(&p).unwrap(),
            ));
        }
    }
    v.sort();
    v
}

/// Synthetic golden files: one per version the real fixtures do not cover (a 14-20 file mixes in the keys that version added).
fn synthetic(version: i64) -> String {
    let lanes = if version >= 17 {
        r#","beatLabLanes":[{"lane":1,"name":"Kick","mute":true}],"beatLabInserts":[{"index":3,"volume":0.5,"pan":-0.25,"mute":false,"solo":false}]"#
    } else {
        ""
    };
    let chans = if version >= 18 {
        r#","beatLabInsertChannels":[{"id":5,"name":"Insert 5","type":"audio","volume":0.75,"pan":0.1,"mute":false,"solo":false,"effects":[{"id":1,"type":"equalizer","enabled":true}]}]"#
    } else {
        ""
    };
    let insert = if version >= 17 { r#","insert":3"# } else { "" };
    format!(
        r#"{{"format":"YamAarStudioProject","version":{version},"id":"g{version}","name":"Golden {version}","futureKey":{{"keep":[1,2,3]}},
"tracks":[{{"id":1,"name":"A","type":"audio"}},{{"id":2,"name":"B","type":"midi"}},{{"id":9,"name":"Ret","type":"return"}},{{"id":10,"name":"Master","type":"master"}}],
"clips":[{{"id":10,"trackId":1,"type":"audio","assetId":"a","start":0,"length":4{insert}}},{{"id":11,"trackId":2,"type":"midi","start":4,"length":4}}]{lanes}{chans}}}"#
    )
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-p2-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// The lines that differ between two project texts.
fn differing(a: &str, b: &str) -> Vec<(String, String)> {
    assert_eq!(a.lines().count(), b.lines().count(), "line counts differ");
    a.lines()
        .zip(b.lines())
        .filter(|(x, y)| x != y)
        .map(|(x, y)| (x.to_string(), y.to_string()))
        .collect()
}

/// Golden rule for one file: migration loses nothing and changes nothing but the version number.
fn check(name: &str, text: &str) {
    let legacy = read_project_str(text).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let from = legacy.version;
    assert!(
        migrate::needs_upgrade_confirmation(&legacy) || from >= TARGET_VERSION,
        "{name}"
    );
    let (m, report) = migrate::migrate(&legacy).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    assert_eq!(m.version, TARGET_VERSION.max(from), "{name}");
    assert_eq!(report.from_version, from);
    assert!(
        Inventory::of(&legacy)
            .lost_in(&Inventory::of(&m))
            .is_empty(),
        "{name}"
    );
    // only the version line differs from the project's own rewrite
    let before = write_project_string(&legacy);
    let after = write_project_string(&m);
    let d = differing(&before, &after);
    assert_eq!(d.len(), 1, "{name}: {d:?}");
    assert!(
        d[0].0.contains("\"version\"")
            && d[0].1.contains(&format!("\"version\": {TARGET_VERSION}")),
        "{name}: {d:?}"
    );
    // repeated save / load cycles are byte-stable and keep the version
    let mut cur = after.clone();
    for i in 0..5 {
        let p = read_project_str(&cur).unwrap_or_else(|e| panic!("{name} cycle {i}: {e:?}"));
        assert_eq!(p.version, TARGET_VERSION);
        let next = write_project_string(&p);
        assert_eq!(next, cur, "{name}: cycle {i} changed the file");
        cur = next;
    }
    // migrating again is a no-op
    let (m2, r2) = migrate::migrate(&m).unwrap();
    assert!(r2.already_current);
    assert_eq!(write_project_string(&m2), after, "{name}");
    // no clip the legacy file had is dropped or re-targeted by the migration
    assert_eq!(
        legacy
            .clips
            .iter()
            .map(|c| (c.id, c.track_id, c.insert_index))
            .collect::<Vec<_>>(),
        m.clips
            .iter()
            .map(|c| (c.id, c.track_id, c.insert_index))
            .collect::<Vec<_>>(),
        "{name}"
    );
}

#[test]
fn every_real_fixture_migrates_losslessly_and_stably() {
    let mut n = 0;
    let mut versions = std::collections::BTreeSet::new();
    for (name, text) in real_fixtures() {
        if read_project_str(&text).is_err() {
            continue; // the fixture that is deliberately invalid
        }
        versions.insert(read_project_str(&text).unwrap().version);
        check(&name, &text);
        n += 1;
    }
    assert!(n >= 35, "only {n} real fixtures were checked");
    assert!(versions.len() >= 6, "{versions:?}");
}

#[test]
fn every_synthetic_version_migrates_losslessly_and_stably() {
    for v in (14..=20).chain([16]) {
        check(&format!("synthetic v{v}"), &synthetic(v));
    }
    // versions 1 and 2 have no `tracks` array: the file is kept as it is and only the version moves
    for v in [1, 2] {
        let text = format!(
            r#"{{"format":"YamAarStudioProject","version":{v},"id":"o{v}","name":"Old","audioClips":[{{"id":1,"file":"x.wav"}}]}}"#
        );
        let p = read_project_str(&text).unwrap();
        let (m, _) = migrate::migrate(&p).unwrap();
        let out = write_project_string(&m);
        assert!(
            out.contains("audioClips") && out.contains("x.wav"),
            "v{v}: {out}"
        );
        assert!(out.contains("\"version\": 22"), "v{v}: {out}");
    }
}

#[test]
fn the_routing_report_names_what_the_file_needed() {
    let p = read_project_str(&synthetic(20)).unwrap();
    let r = migrate::plan(&p);
    assert_eq!(r.from_version, 20);
    assert_eq!(r.routing.via_standalone_insert, 1, "{r:?}"); // clip 10 uses the plain record Insert 3
    assert_eq!(
        r.lanes_now_always_applied, 1,
        "the muted lane now applies everywhere"
    );
    assert!(!r.is_clean());
}

#[test]
fn the_upgrade_save_backs_up_first_and_never_overwrites_a_backup() {
    let dir = tmp("save");
    let path = dir.join("song.yamaarproject");
    let original = synthetic(17);
    fs::write(&path, &original).unwrap();
    let p = read_project_str(&original).unwrap();
    let up = migrate::save_upgraded(&path, &p).unwrap();
    let bak = up.backup.expect("a backup was made");
    assert!(bak.to_string_lossy().ends_with(".v17.bak"), "{bak:?}");
    assert_eq!(
        fs::read_to_string(&bak).unwrap(),
        original,
        "the backup is the original, byte for byte"
    );
    let saved = fs::read_to_string(&path).unwrap();
    assert_eq!(read_project_str(&saved).unwrap().version, 22);
    // a second upgrade of another legacy text to the same path keeps the first backup
    fs::write(&path, synthetic(17).replace("Golden 17", "Edited")).unwrap();
    let p2 = read_project_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let up2 = migrate::save_upgraded(&path, &p2).unwrap();
    let bak2 = up2.backup.unwrap();
    assert_ne!(bak, bak2, "a backup is never overwritten");
    assert_eq!(fs::read_to_string(&bak).unwrap(), original);
    assert!(fs::read_to_string(&bak2).unwrap().contains("Edited"));
}

#[test]
fn a_refused_migration_leaves_the_original_file_alone() {
    let dir = tmp("refuse");
    let path = dir.join("cycle.yamaarproject");
    let text = r#"{"format":"YamAarStudioProject","version":15,"id":"c","name":"C",
"tracks":[{"id":1,"name":"R1","type":"return","sends":[{"id":1,"returnId":2,"level":0.5}]},{"id":2,"name":"R2","type":"return","sends":[{"id":1,"returnId":1,"level":0.5}]}],"clips":[]}"#;
    fs::write(&path, text).unwrap();
    let p = read_project_str(text).unwrap();
    let e = migrate::save_upgraded(&path, &p).unwrap_err();
    assert!(format!("{e:?}").contains("cycle"), "{e:?}");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        text,
        "the original is untouched"
    );
    // a newer-than-known file is never rewritten either
    let newer = text.replace("\"version\":15", "\"version\":99");
    fs::write(&path, &newer).unwrap();
    let q = read_project_str(&newer).unwrap();
    let e = migrate::save_upgraded(&path, &q).unwrap_err();
    assert!(format!("{e:?}").contains("newer"), "{e:?}");
    assert_eq!(fs::read_to_string(&path).unwrap(), newer);
}

#[allow(dead_code)]
fn _path_used(_: &Path) {}

const V21_RACK: &str = r#"{"format":"YamAarStudioProject","version":21,"id":"r","name":"Rack","tracks":[],"clips":[],
"rack":{"channels":[{"id":1,"name":"Kick","source":"kick","volume":1,"pan":0,"routeTrackId":-1,"future":"keep"},{"id":2,"name":"Snare","source":"snare","volume":1,"pan":0,"routeTrackId":-1}],
"patterns":[{"id":1,"name":"Beat","steps":16,"rows":[{"channelId":1,"steps":[[0,100,true],[4,100,true]]}],"notes":[{"channelId":2,"notes":[[60,100,1.0,0.5]]}]}],"selectedPatternId":1}}"#;

#[test]
fn a_v21_rack_upgrades_to_v22_keeping_every_channel_pattern_step_note_and_unknown_key() {
    let dir = tmp("rack22");
    let path = dir.join("song.yamaarproject");
    fs::write(&path, V21_RACK).unwrap();
    let p = read_project_str(V21_RACK).unwrap();
    assert!(
        migrate::needs_upgrade_confirmation(&p),
        "v21 is now a legacy format"
    );
    let before = Inventory::of(&p);
    assert_eq!(
        (
            before.rack_channels,
            before.rack_patterns,
            before.rack_steps,
            before.rack_notes
        ),
        (2, 1, 2, 1)
    );
    let up = migrate::save_upgraded(&path, &p).unwrap();
    assert!(up.report.rack_issues.is_empty());
    let bak = up.backup.expect("the v21 file was backed up first");
    assert!(bak.to_string_lossy().ends_with(".v21.bak"), "{bak:?}");
    assert_eq!(fs::read_to_string(&bak).unwrap(), V21_RACK, "byte for byte");
    let back = read_project_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back.version, 22);
    assert!(before.lost_in(&Inventory::of(&back)).is_empty());
    let rack = yamaar_model::rack::Rack::read(&back.raw).unwrap();
    assert_eq!(
        rack.channels[0].raw.get("future").and_then(|v| v.as_str()),
        Some("keep")
    );
    // saving it again is stable
    assert_eq!(
        write_project_string(&back),
        write_project_string(&read_project_str(&write_project_string(&back)).unwrap())
    );
}

#[test]
fn duplicate_rack_ids_stop_the_migration_and_dangling_references_are_reported_and_kept() {
    let dir = tmp("rackbad");
    let path = dir.join("dup.yamaarproject");
    let dup = V21_RACK.replace("\"id\":2,\"name\":\"Snare\"", "\"id\":1,\"name\":\"Snare\"");
    fs::write(&path, &dup).unwrap();
    let p = read_project_str(&dup).unwrap();
    let e = migrate::save_upgraded(&path, &p).unwrap_err();
    assert!(format!("{e:?}").contains("used twice"), "{e:?}");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        dup,
        "the original is untouched"
    );
    // a step row for a channel that does not exist is reported, kept, and does not stop the upgrade
    let dangling = V21_RACK.replace("\"channelId\":1,\"steps\"", "\"channelId\":9,\"steps\"");
    let p = read_project_str(&dangling).unwrap();
    let (m, report) = migrate::migrate(&p).unwrap();
    assert!(
        report.rack_issues.iter().any(|i| i.contains("channel 9")),
        "{:?}",
        report.rack_issues
    );
    assert!(!report.is_clean());
    assert_eq!(Inventory::of(&m).rack_steps, 2, "the row is kept");
}

/// Files from Campaign 6 on carry a Mixer Graph layout, a hosted plug-in effect and per-effect automation / side-chain data.
/// Migrating (from v21) or re-saving (v22) loses none of it, changes nothing but the version line, and is byte-stable.
#[test]
fn mixer_graph_layout_hosted_plugins_and_effect_data_survive_migration_and_resaving() {
    for version in [20, 21, 22] {
        let text = format!(
            r#"{{"format":"YamAarStudioProject","version":{version},"id":"c6","name":"C6","mixerGraph":{{"nodes":[{{"track":1,"x":40,"y":12.5}}],"zoom":2}},"futureKey":[1,2],
"tracks":[{{"id":1,"name":"A","type":"audio","parentId":3,"automation":[{{"beat":0,"value":0.5,"curve":"smooth"}}],
 "effects":[{{"id":7,"type":"plugin","name":"Gain","enabled":true,"plugin":{{"identifier":"VST3-Gain-00112233445566778899AABBCCDDEEFF","description":"Gain","manufacturer":"X","format":"VST3","instrument":false,"state":"AAEC"}},
   "automation":[{{"paramId":4,"points":[{{"beat":1,"value":0.25,"curve":"hold"}}]}}],"sidechain":{{"enabled":true,"track":2}}}}]}},
 {{"id":2,"name":"B","type":"audio"}},{{"id":3,"name":"Bus","type":"folder"}},{{"id":10,"name":"Master","type":"master"}}],
"clips":[]}}"#
        );
        if version < TARGET_VERSION {
            check(&format!("campaign6 v{version}"), &text);
        } else {
            // already current: re-saving is byte-stable
            let once = write_project_string(&read_project_str(&text).unwrap());
            assert_eq!(
                write_project_string(&read_project_str(&once).unwrap()),
                once
            );
        }
        let p = read_project_str(&text).unwrap();
        let (m, _) = migrate::migrate(&p).unwrap();
        let out = write_project_string(&m);
        for needle in [
            "mixerGraph",
            "\"zoom\"",
            "futureKey",
            "VST3-Gain-00112233445566778899AABBCCDDEEFF",
            "AAEC",
            "paramId",
            "\"hold\"",
            "\"smooth\"",
            "sidechain",
        ] {
            assert!(out.contains(needle), "v{version}: lost {needle}");
        }
        assert_eq!(
            yamaar_model::routing::graph_positions(&m),
            vec![(1, 40.0, 12.5)]
        );
    }
}
