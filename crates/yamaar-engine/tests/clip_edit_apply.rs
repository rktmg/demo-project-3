//! Region operations on a project clip: `audioEdit` written, length follows, persisted through the project text.
use yamaar_engine::clip_edit::ClipEdit;
use yamaar_engine::clip_edit_apply::{apply_region_op, clip_edit_of, copy_region, RegionOp};
use yamaar_model::Clip;

const BPM: f64 = 120.0; // 2 beats per second

fn clip() -> Clip {
    Clip::new_audio(1, 1, "a", 8.0, 8.0) // 4 s of a 10 s file
}

#[test]
fn delete_closes_the_gap_and_shortens_the_clip() {
    let mut c = clip();
    assert!(apply_region_op(
        &mut c,
        10.0,
        BPM,
        &RegionOp::Delete(1.0, 2.0)
    ));
    let e = ClipEdit::from_clip_raw(&c.raw).unwrap();
    assert_eq!(e.segments, vec![(0.0, 1.0), (2.0, 4.0)]);
    assert!((c.length - 6.0).abs() < 1e-9);
    assert_eq!(c.start, 8.0);
}

#[test]
fn crop_reverse_and_insert() {
    let mut c = clip();
    assert!(apply_region_op(
        &mut c,
        10.0,
        BPM,
        &RegionOp::Crop(1.0, 3.0)
    ));
    assert!((c.length - 4.0).abs() < 1e-9);
    assert!(apply_region_op(&mut c, 10.0, BPM, &RegionOp::Reverse(true)));
    assert!(clip_edit_of(&c, 10.0, BPM).reverse);
    assert!(apply_region_op(
        &mut c,
        10.0,
        BPM,
        &RegionOp::Reverse(false)
    ));
    let piece = copy_region(&c, 10.0, BPM, 0.0, 1.0);
    assert!(apply_region_op(
        &mut c,
        10.0,
        BPM,
        &RegionOp::Insert(2.0, piece)
    ));
    assert!((c.length - 6.0).abs() < 1e-9, "{}", c.length);
}

#[test]
fn nothing_changes_for_empty_ranges_other_kinds_or_unknown_files() {
    let mut c = clip();
    let before = c.clone();
    assert!(!apply_region_op(
        &mut c,
        10.0,
        BPM,
        &RegionOp::Delete(1.0, 1.0)
    ));
    assert!(!apply_region_op(
        &mut c,
        0.0,
        BPM,
        &RegionOp::Delete(0.0, 1.0)
    ));
    assert!(
        !apply_region_op(&mut c, 10.0, BPM, &RegionOp::Delete(0.0, 4.0)),
        "deleting everything is refused"
    );
    assert_eq!(c.length, before.length);
    assert!(c.raw.get("audioEdit").is_none());
}

#[test]
fn the_edit_survives_saving_and_unknown_keys_are_kept() {
    let mut c = clip();
    assert!(apply_region_op(
        &mut c,
        10.0,
        BPM,
        &RegionOp::Delete(1.0, 2.0)
    ));
    let mut e = c.raw.get("audioEdit").unwrap().as_obj().unwrap().clone();
    e.set("futureKey", yamaar_core::Value::Num(7.0));
    c.raw.set("audioEdit", yamaar_core::Value::Obj(e));
    assert!(apply_region_op(&mut c, 10.0, BPM, &RegionOp::Reverse(true)));
    assert_eq!(
        c.raw
            .get("audioEdit")
            .unwrap()
            .as_obj()
            .unwrap()
            .get("futureKey")
            .unwrap()
            .f64_or(0.0),
        7.0
    );
}
