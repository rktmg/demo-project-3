//! Compatibility tests against real project files written by the original application (copied fixtures; originals untouched).
use std::path::PathBuf;
use yamaar_core::Value;
use yamaar_project::{json, read_project_str, write_project_string};

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/projects")
}

struct Row {
    name: String,
    version: Option<i64>,
    tracks: usize,
    clips: usize,
    kinds: Vec<String>,
}

fn index() -> Vec<Row> {
    let text = std::fs::read_to_string(fixture_dir().join("INDEX.txt")).unwrap();
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let c: Vec<&str> = l.split(" | ").collect();
            let mut kinds: Vec<String> = c[6]
                .trim_matches(|ch| ch == '[' || ch == ']')
                .split(',')
                .map(|s| s.trim().trim_matches('\'').to_string())
                .filter(|s| !s.is_empty())
                .collect();
            kinds.sort();
            kinds.dedup();
            Row {
                name: c[0].into(),
                version: c[3].parse().ok(),
                tracks: c[4].parse().unwrap(),
                clips: c[5].parse().unwrap(),
                kinds,
            }
        })
        .collect()
}

#[test]
fn index_lists_36_fixtures_and_all_files_exist() {
    let rows = index();
    assert_eq!(rows.len(), 36);
    for r in &rows {
        assert!(fixture_dir().join(&r.name).exists(), "{}", r.name);
    }
}

#[test]
fn every_fixture_reads_with_the_documented_counts() {
    let mut versions = std::collections::BTreeSet::new();
    for r in index() {
        let text = std::fs::read_to_string(fixture_dir().join(&r.name)).unwrap();
        match r.version {
            None => {
                assert!(
                    read_project_str(&text).is_err(),
                    "{} must be rejected",
                    r.name
                );
            }
            Some(v) => {
                let p = read_project_str(&text).unwrap_or_else(|e| panic!("{}: {e}", r.name));
                assert_eq!(p.version, v, "{}", r.name);
                assert_eq!(p.tracks.len(), r.tracks, "{} tracks", r.name);
                assert_eq!(p.clips.len(), r.clips, "{} clips", r.name);
                let mut kinds: Vec<String> = p
                    .tracks
                    .iter()
                    .flat_map(|t| t.effects.iter().map(|e| e.kind.tag().to_string()))
                    .collect();
                kinds.sort();
                kinds.dedup();
                assert_eq!(kinds, r.kinds, "{} effect kinds", r.name);
                assert!(p.warnings.is_empty(), "{}: {:?}", r.name, p.warnings);
                versions.insert(v);
            }
        }
    }
    assert_eq!(
        versions.into_iter().collect::<Vec<_>>(),
        vec![3, 5, 6, 8, 9, 10, 11, 13],
        "versions covered by real fixtures"
    );
}

#[test]
fn identity_roundtrip_is_semantically_exact_for_every_fixture() {
    let mut byte_identical = 0;
    let mut total = 0;
    for r in index().into_iter().filter(|r| r.version.is_some()) {
        let text = std::fs::read_to_string(fixture_dir().join(&r.name)).unwrap();
        let original = json::parse(&text, 64).unwrap();
        let p = read_project_str(&text).unwrap();
        let out = write_project_string(&p);
        let reparsed = json::parse(&out, 64).unwrap();
        assert_eq!(
            reparsed, original,
            "{}: value tree changed by load/save",
            r.name
        );
        // second generation is a fixed point
        assert_eq!(
            write_project_string(&read_project_str(&out).unwrap()),
            out,
            "{}: save is not idempotent",
            r.name
        );
        total += 1;
        if out == text {
            byte_identical += 1;
        }
    }
    // Files whose numbers were hand-formatted (e.g. "8.0") cannot be byte identical; report honestly.
    println!("byte-identical re-save: {byte_identical} of {total} fixtures");
    assert_eq!(total, 35);
    assert!(byte_identical >= 1);
}

#[test]
fn unknown_fields_and_order_survive_an_edit() {
    let text = std::fs::read_to_string(fixture_dir().join("v13_51f82dda99.yamaarproject")).unwrap();
    let mut doc = json::parse(&text, 64).unwrap();
    // inject unknown keys at several levels
    if let Value::Obj(root) = &mut doc {
        root.set("futureRootKey", Value::Str("keep me".into()));
        if let Some(Value::Arr(tracks)) = root.get_mut("tracks") {
            if let Value::Obj(t) = &mut tracks[0] {
                t.set(
                    "futureTrackKey",
                    Value::Arr(vec![Value::Num(1.0), Value::Null]),
                );
            }
        }
    }
    let mut p = read_project_str(&json::write(&doc, 1)).unwrap();
    // typed edit: change one track's volume and mute
    p.tracks[0].volume = 0.25;
    p.tracks[0].mute = true;
    let out = json::parse(&write_project_string(&p), 64).unwrap();
    // expected = the injected document with exactly those two values changed
    let mut expected = doc.clone();
    if let Value::Obj(root) = &mut expected {
        if let Some(Value::Arr(tracks)) = root.get_mut("tracks") {
            if let Value::Obj(t) = &mut tracks[0] {
                t.set("volume", Value::Num(0.25));
                t.set("mute", Value::Bool(true));
            }
        }
    }
    assert_eq!(
        out, expected,
        "only the edited fields differ; unknown fields are preserved in place"
    );
}

#[test]
fn plugin_state_blob_is_preserved_exactly() {
    let text = std::fs::read_to_string(fixture_dir().join("v6_6e36b72409.yamaarproject")).unwrap();
    let original = json::parse(&text, 64).unwrap();
    let collect = |v: &Value, out: &mut Vec<String>| {
        fn walk(v: &Value, out: &mut Vec<String>) {
            match v {
                Value::Obj(o) => {
                    for (k, x) in o.iter() {
                        if k == "state" {
                            if let Some(s) = x.as_str() {
                                out.push(s.to_string());
                            }
                        }
                        walk(x, out);
                    }
                }
                Value::Arr(a) => a.iter().for_each(|x| walk(x, out)),
                _ => {}
            }
        }
        walk(v, out)
    };
    let mut before = Vec::new();
    collect(&original, &mut before);
    assert!(!before.is_empty(), "fixture holds plug-in state");
    let mut p = read_project_str(&text).unwrap();
    p.name = "renamed".into();
    p.tracks[0].volume = 0.5;
    let mut after = Vec::new();
    collect(
        &json::parse(&write_project_string(&p), 64).unwrap(),
        &mut after,
    );
    assert_eq!(before, after);
    assert!(
        before.iter().all(|s| s.len() > 100),
        "opaque base64 blobs, not interpreted"
    );
}

#[test]
fn hand_written_edge_cases() {
    // version-1 style file: no tracks array → no arrangement, rest preserved
    let v1 = "{\"format\":\"YamAarStudioProject\",\"version\":1,\"name\":\"Old\",\"audioClips\":[{\"x\":1}]}";
    let p = read_project_str(v1).unwrap();
    assert!(!p.has_arrangement);
    let out = json::parse(&write_project_string(&p), 64).unwrap();
    assert_eq!(out, json::parse(v1, 64).unwrap());
    // newer than known: accepted and flagged
    let v99 = "{\"format\":\"YamAarStudioProject\",\"version\":99}";
    assert!(read_project_str(v99).unwrap().is_newer_than_known());
    // wrong format tag, non-object, garbage
    for bad in ["{}", "[]", "{\"format\":\"Other\"}", "nonsense", ""] {
        assert!(read_project_str(bad).is_err(), "{bad}");
    }
    // non-object entries are reported, not silently dropped
    let w = read_project_str(
        "{\"format\":\"YamAarStudioProject\",\"tracks\":[1,{\"id\":2}],\"clips\":[]}",
    )
    .unwrap();
    assert_eq!(w.tracks.len(), 1);
    assert_eq!(w.warnings.len(), 1);
}

#[test]
fn bom_and_large_ids_and_unicode() {
    let text = "\u{feff}{\"format\":\"YamAarStudioProject\",\"name\":\"\u{928}\u{947}\u{92a}\u{93e}\u{932}\u{940} \u{1F3B5}\",\"tracks\":[{\"id\":3,\"colour\":4294967295,\"type\":\"audio\"}]}";
    let p = read_project_str(text).unwrap();
    assert_eq!(
        p.name,
        "\u{928}\u{947}\u{92a}\u{93e}\u{932}\u{940} \u{1F3B5}"
    );
    assert_eq!(p.tracks[0].colour, u32::MAX);
    let out = write_project_string(&p);
    assert!(out.contains("4294967295"));
    assert!(out.contains("\u{928}\u{947}\u{92a}\u{93e}\u{932}\u{940} \u{1F3B5}"));
}
