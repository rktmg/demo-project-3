//! What a loaded project keeps of its file: unknown data is preserved, the modelled lists are not held twice.

use std::fs;
use std::path::PathBuf;
use yamaar_core::Value;
use yamaar_project::{json, read_project_str, write_project_string};

const LISTS: [&str; 3] = ["assets", "tracks", "clips"];

fn sample() -> String {
    r#"{"format":"YamAarStudioProject","version":22,"id":"p","name":"n","futureFirst":{"a":[1,2]},
"assets":[],
"tracks":[{"id":1,"name":"Lead","type":"midi","futureTrack":7},"not a track"],
"futureBetween":true,
"clips":[{"id":2,"trackId":1,"type":"midi","name":"c","start":0,"length":4,"futureClip":"x",
"notes":[{"pitch":60,"start":0,"length":1,"velocity":100}]},12],
"futureLast":"z"}"#
        .to_string()
}

fn keys(text: &str) -> Vec<String> {
    let v = json::parse(text, json::DEFAULT_MAX_DEPTH).unwrap();
    v.as_obj().unwrap().keys().map(str::to_string).collect()
}

#[test]
fn a_loaded_project_does_not_hold_the_modelled_lists_twice() {
    let p = read_project_str(&sample()).unwrap();
    for k in LISTS {
        assert_eq!(p.raw.get(k), Some(&Value::Arr(Vec::new())), "{k}");
    }
    assert_eq!((p.tracks.len(), p.clips.len()), (1, 1));
}

#[test]
fn saving_keeps_key_order_and_every_unknown_key() {
    let src = sample();
    let out = write_project_string(&read_project_str(&src).unwrap());
    let order: Vec<String> = keys(&out)
        .into_iter()
        .filter(|k| keys(&src).contains(k))
        .collect();
    assert_eq!(order, keys(&src));
    for word in [
        "futureFirst",
        "futureBetween",
        "futureLast",
        "futureTrack",
        "futureClip",
    ] {
        assert!(out.contains(word), "{word} was lost");
    }
    // and the written file is a fixed point
    assert_eq!(write_project_string(&read_project_str(&out).unwrap()), out);
}

#[test]
fn an_edit_is_what_gets_saved() {
    let mut p = read_project_str(&sample()).unwrap();
    p.clips[0].length = 9.0;
    p.tracks[0].name = "Renamed".into();
    let q = read_project_str(&write_project_string(&p)).unwrap();
    assert_eq!(q.clips[0].length, 9.0);
    assert_eq!(q.tracks[0].name, "Renamed");
}

/// A version 1 / 2 file has no arrangement: its lists are not modelled, so `raw` is the only copy and stays.
#[test]
fn a_file_without_an_arrangement_keeps_its_lists() {
    let src = r#"{"format":"YamAarStudioProject","version":2,"name":"old",
"audioClips":[{"id":1,"file":"a.wav"}],"clips":[{"id":3}]}"#;
    let p = read_project_str(src).unwrap();
    assert!(!p.has_arrangement);
    for k in ["audioClips", "clips"] {
        assert_eq!(
            p.raw.get(k).and_then(|v| v.as_arr()).map(<[Value]>::len),
            Some(1),
            "{k}"
        );
    }
    let out = write_project_string(&p);
    assert!(out.contains("a.wav") && out.contains("\"audioClips\""));
}

#[test]
fn every_real_fixture_saves_to_a_fixed_point_with_its_key_order() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/projects");
    let mut read = 0;
    for e in fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_none_or(|x| x != "yamaarproject") {
            continue;
        }
        let src = fs::read_to_string(&path).unwrap();
        let Ok(p) = read_project_str(&src) else {
            continue;
        };
        read += 1;
        let out = write_project_string(&p);
        let order: Vec<String> = keys(&out)
            .into_iter()
            .filter(|k| keys(&src).contains(k))
            .collect();
        let had: Vec<String> = keys(&src)
            .into_iter()
            .filter(|k| keys(&out).contains(k))
            .collect();
        assert_eq!(order, had, "{}", path.display());
        assert_eq!(
            write_project_string(&read_project_str(&out).unwrap()),
            out,
            "{}",
            path.display()
        );
    }
    assert!(read > 20, "only {read} fixtures were read");
}
