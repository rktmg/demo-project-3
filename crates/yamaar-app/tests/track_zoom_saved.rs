//! The vertical navigation bar's track height zoom is saved with the project as `trackHeightZoom` and restored on open.
use yamaar_app::project_view::{apply_ui_to_project, sample_project, studio_from_project};

#[test]
fn the_track_zoom_is_saved_and_restored_on_open() {
    let mut p = sample_project();
    let mut st = studio_from_project(&p);
    assert_eq!(st.track_zoom, 1.0, "a project without the key opens at 1");
    st.track_zoom = 2.0;
    apply_ui_to_project(&st, &mut p);
    assert_eq!(p.settings.track_height_zoom, 2.0);
    let text = yamaar_project::write_project_string(&p);
    assert!(text.contains("\"trackHeightZoom\""), "the key is written");
    let q = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(studio_from_project(&q).track_zoom, 2.0);
}

#[test]
fn an_unzoomed_project_reads_back_at_one_and_an_out_of_range_value_is_clamped() {
    let mut p = sample_project();
    let st = studio_from_project(&p);
    apply_ui_to_project(&st, &mut p);
    let text = yamaar_project::write_project_string(&p);
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(
        back.settings.track_height_zoom, 1.0,
        "an unzoomed project reads back at 1"
    );
    p.settings.track_height_zoom = 9.0;
    let text = yamaar_project::write_project_string(&p);
    let q = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(q.settings.track_height_zoom, 3.0);
    assert_eq!(studio_from_project(&q).track_zoom, 3.0);
}
