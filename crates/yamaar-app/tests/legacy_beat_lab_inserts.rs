//! Legacy Beat Lab keys (G02, part): a file with the original's `beatLabInserts` records and a track `outInsert` opens and
//! saves them unchanged, so no Beat Lab data is lost. AUTOMATED. The behaviour of these records (insert strips, faders,
//! routing to a return) is implemented since G02; this test covers the file round trip only.

#[test]
fn beat_lab_insert_records_and_track_output_inserts_survive_open_and_save() {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    use yamaar_model::inserts::{InsertRec, InsertSettings};
    let st = |volume, pan, mute, solo| InsertSettings {
        volume,
        pan,
        mute,
        solo,
    };
    p.inserts = vec![
        InsertRec::new(3, st(0.5, -0.25, true, false)),
        InsertRec::new(7, st(1.0, 0.0, false, true)),
    ];
    let text = yamaar_project::write_project_string(&p);
    let back = yamaar_project::read_project_str(&text).expect("the file opens");
    // G02: the records are now parsed into the model (`inserts`) and written back from it
    assert_eq!(back.inserts.len(), 2);
    let r0 = &back.inserts[0];
    assert_eq!(r0.index, 3);
    assert_eq!(r0.settings.volume, 0.5);
    assert_eq!(r0.settings.pan, -0.25);
    assert!(r0.settings.mute && !r0.settings.solo);
    let r1 = &back.inserts[1];
    assert_eq!(r1.index, 7);
    assert!(r1.settings.solo && !r1.settings.mute);
    // a second save is byte-identical: nothing moves
    assert_eq!(yamaar_project::write_project_string(&back), text);
}
