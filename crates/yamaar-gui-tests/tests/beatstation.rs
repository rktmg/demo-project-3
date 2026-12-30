#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::beatstation::draw_beat_station;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
use yamaar_ui::studio::beat_station_state;

#[test]
fn default_pattern_matches_original() {
    let st = beat_station_state(&preset_palette(0));
    assert_eq!(st.channels.len(), 4);
    let on = |i: usize| -> Vec<usize> {
        st.channels[i]
            .steps
            .iter()
            .enumerate()
            .filter(|(_, s)| s.0)
            .map(|(k, _)| k)
            .collect()
    };
    assert_eq!(on(0), vec![0, 4, 8, 12]);
    assert!(on(1).is_empty());
    assert_eq!(on(2), vec![4, 12]);
    assert_eq!(on(3), vec![2, 6, 10, 14]);
}

#[test]
fn beat_station_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let (w, h) = (1155u32, 290u32);
    let p = preset_palette(0);
    let mut c = Canvas::new(w, h, 1.0);
    c.begin_frame(None);
    draw_beat_station(
        &mut c,
        &p,
        &f,
        Rect::new(0.0, 0.0, w as f32, h as f32),
        &beat_station_state(&p),
    );
    approved::check("beatstation", &c, (0, 0, w, h));
}

/// Campaign 11: scrolled rows are clipped to the band - they never paint over the picker or the velocity lane, and the
/// scrolled picture really differs inside the band (rows moved, scroll bar thumb moved).
#[test]
fn scrolled_rows_stay_inside_their_band() {
    use yamaar_ui::beatstation::{lane_area, max_scroll_y, LANE_H, PICKER_H};
    let Some(f) = UiFonts::load() else { return };
    let p = preset_palette(0);
    let (w, h) = (1155u32, 290u32);
    let mut st = beat_station_state(&p);
    let base = st.channels[0].clone();
    st.channels = (0..32).map(|_| base.clone()).collect();
    let render = |sy: f32| {
        let mut s = st.clone();
        s.scroll_y = sy;
        let mut c = Canvas::new(w, h, 1.0);
        c.begin_frame(None);
        draw_beat_station(&mut c, &p, &f, Rect::new(0.0, 0.0, w as f32, h as f32), &s);
        let px = c.pixmap();
        (0..h)
            .map(|y| (0..w).map(|x| px.get(x, y)).collect::<Vec<u32>>())
            .collect::<Vec<_>>()
    };
    let max = max_scroll_y(32, h as f32);
    assert!(max > 0.0);
    let (top, bottom) = (render(0.0), render(max));
    let _ = lane_area(w as f32, h as f32);
    for y in 0..PICKER_H as usize {
        assert_eq!(
            top[y], bottom[y],
            "picker row {y} must not depend on the row scroll"
        );
    }
    for y in (h as f32 - LANE_H) as usize..h as usize {
        assert_eq!(
            top[y], bottom[y],
            "lane row {y} must not depend on the row scroll"
        );
    }
    let band = PICKER_H as usize..(h as f32 - LANE_H) as usize;
    assert!(
        band.clone().any(|y| top[y] != bottom[y]),
        "the band changed when scrolled"
    );
}
