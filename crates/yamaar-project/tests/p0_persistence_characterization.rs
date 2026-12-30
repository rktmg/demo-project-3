//! P0 characterization tests T5 and T13 (Master Architecture planning package, `P0_CHARACTERIZATION_TESTS.md`).
//! They pin today's file behaviour through the public reader / writer only. Test-only: no production code is touched.
//! `current_*` = stays or only moves; the legacy Insert record formats here become the v17 / v18 migration goldens (P1).

use yamaar_project::{read_project_str, write_project_string};

/// A version-17 file: an old-style `beatLabInserts` record list plus a track `outInsert`.
const V17: &str = r#"{
 "format": "YamAarStudioProject",
 "version": 17,
 "id": "p0-v17",
 "name": "V17",
 "tracks": [
  {"id": 1, "name": "A", "type": "audio", "outInsert": 9},
  {"id": 2, "name": "B", "type": "audio", "insertNumber": 4},
  {"id": 9, "name": "Ret", "type": "return"}
 ],
 "clips": [
  {"id": 10, "trackId": 1, "type": "audio", "assetId": "a", "start": 0, "length": 4, "insert": 3},
  {"id": 11, "trackId": 2, "type": "audio", "assetId": "b", "start": 4, "length": 4, "insert": 4}
 ],
 "beatLabInserts": [
  {"index": 3, "volume": 0.5, "pan": -0.25, "mute": true, "solo": false},
  {"index": 7, "volume": 1, "pan": 0, "mute": false, "solo": true}
 ]
}
"#;

/// T5 (v17): the plain Insert records and the routing keys survive open and save; a second save is byte-identical.
#[test]
fn current_insert_records_roundtrip_v17() {
    let p = read_project_str(V17).expect("a v17 file opens");
    assert_eq!(p.version, 17);
    assert_eq!(p.inserts.len(), 2);
    assert_eq!(p.inserts[0].index, 3);
    assert_eq!(p.inserts[0].settings.volume, 0.5);
    assert_eq!(p.inserts[0].settings.pan, -0.25);
    assert!(p.inserts[0].settings.mute && !p.inserts[0].settings.solo);
    assert_eq!(p.inserts[1].index, 7);
    assert!(p.inserts[1].settings.solo);
    assert_eq!(p.tracks[0].out_insert, 9, "a track output insert");
    assert_eq!(
        p.tracks[1].insert_number, 4,
        "a track that is the strip of Insert 4"
    );
    assert_eq!(p.clips[0].insert_index, 3);
    assert_eq!(p.clips[1].insert_index, 4);
    let once = write_project_string(&p);
    assert!(once.contains("\"version\": 17"), "{once}");
    let back = read_project_str(&once).unwrap();
    assert_eq!(back.inserts, p.inserts);
    assert_eq!(back.tracks[0].out_insert, 9);
    assert_eq!(back.tracks[1].insert_number, 4);
    assert_eq!(back.clips[0].insert_index, 3);
    assert_eq!(
        write_project_string(&back),
        once,
        "a second save changes nothing"
    );
}

/// T5 (v18): Insert channel records (`beatLabInsertChannels`, a full channel with effects) survive; the file stays version 18.
#[test]
fn current_insert_records_roundtrip_v18() {
    let text = V17
        .replace("\"version\": 17", "\"version\": 18")
        .replace(
            "\"beatLabInserts\": [",
            "\"beatLabInsertChannels\": [\n  {\"id\": 5, \"name\": \"Insert 5\", \"type\": \"audio\", \"volume\": 0.75, \"pan\": 0.1, \"mute\": false, \"solo\": false,\n   \"effects\": [{\"id\": 1, \"type\": \"equalizer\", \"enabled\": true}]}\n ],\n \"beatLabInserts\": [",
        );
    let p = read_project_str(&text).expect("a v18 file opens");
    assert_eq!(p.version, 18);
    assert_eq!(p.insert_channels.len(), 1, "{:?}", p.warnings);
    assert_eq!(p.insert_channels[0].id, 5);
    assert_eq!(p.insert_channels[0].volume, 0.75);
    assert_eq!(p.insert_channels[0].effects.len(), 1);
    // the channel wins over a plain record with the same number only; records 3 and 7 are different numbers
    assert_eq!(p.inserts.len(), 2);
    let once = write_project_string(&p);
    assert!(once.contains("\"version\": 18"), "{once}");
    // the first save normalises the effect record (it gains an empty `params` list); from then on the file is stable
    let back = read_project_str(&once).unwrap();
    assert_eq!(back.insert_channels.len(), 1);
    assert_eq!(back.insert_channels[0].id, 5);
    assert_eq!(back.insert_channels[0].volume, 0.75);
    assert_eq!(back.insert_channels[0].effects.len(), 1);
    assert_eq!(back.inserts, p.inserts);
    assert_eq!(write_project_string(&back), once);
}

/// T13: keys this program does not know - at the root, on a track and on a clip - are written back unchanged.
#[test]
fn current_save_load_preserves_unknown_keys() {
    let text = r#"{
 "format": "YamAarStudioProject",
 "version": 16,
 "id": "p0-raw",
 "name": "Raw",
 "futureRootKey": {"a": [1, 2, 3], "b": "kept"},
 "tracks": [
  {"id": 1, "name": "A", "type": "audio", "futureTrackKey": "t"}
 ],
 "clips": [
  {"id": 10, "trackId": 1, "type": "audio", "assetId": "a", "start": 0, "length": 4, "futureClipKey": 42}
 ]
}
"#;
    let p = read_project_str(text).unwrap();
    let out = write_project_string(&p);
    for needle in [
        "futureRootKey",
        "\"kept\"",
        "futureTrackKey",
        "futureClipKey",
        "42",
    ] {
        assert!(out.contains(needle), "{needle} was lost:\n{out}");
    }
    // and an edit of a known field does not drop them
    let mut q = p.clone();
    q.tracks[0].volume = 0.25;
    q.name = "Raw 2".into();
    let out2 = write_project_string(&q);
    for needle in ["futureRootKey", "futureTrackKey", "futureClipKey"] {
        assert!(
            out2.contains(needle),
            "{needle} was lost by an edit:\n{out2}"
        );
    }
    // and the result opens again with the same keys
    let again = write_project_string(&read_project_str(&out2).unwrap());
    assert_eq!(again, out2);
}
