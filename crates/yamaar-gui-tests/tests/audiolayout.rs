//! The Audio Editor layout rules, ported from the original's `Tests/AudioEditorLayoutTests.cpp` (same cases and checks).
use yamaar_ui::audiolayout::LItem::*;
use yamaar_ui::audiolayout::*;

fn check_size(w: i32, h: i32, wanted: bool) {
    let l = compute(w, h, wanted);
    let editor = IRect::new(0, 0, w, h);
    let mut y = -1;
    for i in 0..ITEM_COUNT {
        let r = l.items[i];
        if r.empty() {
            continue;
        }
        assert!(
            r.inside(&l.toolbar) && r.inside(&editor),
            "{w}x{h} item {i}"
        );
        if y < 0 {
            y = r.y;
        }
        assert_eq!(r.y, y, "{w}x{h}");
        assert!(r.w >= 24 && r.h >= 24, "{w}x{h}");
        for k in i + 1..ITEM_COUNT {
            assert!(!r.overlaps(&l.items[k]), "{w}x{h} {i} {k}");
        }
    }
    for i in [
        Undo, Redo, Cut, Copy, Paste, Delete, Split, TrimMenu, Play, Loop, Fit,
    ] {
        assert!(l.shown(i), "{w}x{h} {i:?}");
    }
    assert!(
        (l.shown(FadesMenu) && l.shown(ProcessMenu) && l.shown(TempoMenu)) || l.shown(EditMenu),
        "{w}x{h}"
    );
    assert!(
        (l.shown(ZoomOut) && l.shown(ZoomIn)) || l.shown(ZoomMenu),
        "{w}x{h}"
    );
    assert!(l.shown(ViewToggle) || l.shown(ZoomMenu), "{w}x{h}");
    assert_eq!(l.shown(ViewToggle), l.shown(ZoomIn), "{w}x{h}");
    assert!(!(l.shown(EditMenu) && l.shown(FadesMenu)), "{w}x{h}");

    assert!(l.lanes_h >= MIN_LANES_HEIGHT, "{w}x{h}");
    assert!(
        l.wave.inside(&editor) && l.scroll_bar.inside(&editor),
        "{w}x{h}"
    );
    assert!(
        !l.wave.overlaps(&l.toolbar)
            && !l.wave.overlaps(&l.scroll_bar)
            && !l.scroll_bar.overlaps(&l.toolbar),
        "{w}x{h}"
    );
    assert_eq!(l.wave.y, l.toolbar.bottom(), "{w}x{h}");
    assert_eq!(l.mixed_lane, l.lanes_h < 80, "{w}x{h}");
    if l.inspector_column {
        assert!(wanted, "{w}x{h}");
        assert!(l.inspector.inside(&editor), "{w}x{h}");
        assert!(
            !l.inspector.overlaps(&l.wave)
                && !l.inspector.overlaps(&l.toolbar)
                && !l.inspector.overlaps(&l.scroll_bar),
            "{w}x{h}"
        );
        assert!(
            l.inspector.h - INSPECTOR_TABS_H >= TALLEST_PAGE_H,
            "{w}x{h}"
        );
        assert!(l.wave.w >= MIN_WAVE_WIDTH_BESIDE_INSPECTOR, "{w}x{h}");
    } else {
        assert!(l.inspector.empty() && l.wave.w == w, "{w}x{h}");
    }
}

#[test]
fn every_supported_size_keeps_one_toolbar_row_and_the_waveform() {
    let mut w = 480;
    while w <= 3840 {
        let mut h = 110;
        while h <= 2000 {
            for wanted in [true, false] {
                check_size(w, h, wanted);
            }
            h += 13;
        }
        w += 11;
    }
    for w in [
        480, 481, 650, 651, 899, 900, 999, 1000, 1057, 1280, 1440, 2560, 3840,
    ] {
        for h in [110, 111, 169, 170, 191, 192, 274, 290, 480, 481, 732, 2000] {
            check_size(w, h, true);
        }
    }
}

#[test]
fn the_measured_editor_bar_sizes() {
    let mut l = compute(1057, 290, true);
    assert!(
        l.size_class == SizeClass::Standard && l.menu_names && l.inspector_column && !l.mixed_lane
    );
    assert!(
        l.shown(FadesMenu)
            && l.shown(ProcessMenu)
            && l.shown(TempoMenu)
            && l.shown(ZoomOut)
            && l.shown(ViewToggle)
    );
    l = compute(650, 274, true);
    assert!(l.size_class == SizeClass::Narrow && !l.inspector_column && !l.shown(InspectorToggle));
    assert!(l.shown(FadesMenu) && l.shown(ProcessMenu) && l.shown(TempoMenu));
    l = compute(1057, 111, true);
    assert!(
        l.size_class == SizeClass::Minimum
            && l.mixed_lane
            && l.lanes_h >= 52
            && l.marker_h == 0
            && !l.inspector_column
    );
    l = compute(480, 170, true);
    assert!(l.shown(EditMenu) && !l.shown(FadesMenu) && l.shown(ZoomMenu) && !l.shown(ClipLabel));
    l = compute(1057, 732, true);
    assert!(l.size_class == SizeClass::Large && l.inspector_column && !l.mixed_lane);
}

#[test]
fn folding_goes_step_by_step_and_never_wraps() {
    let mut last = 0;
    for w in (480..=3840).rev() {
        let l = compute(w, 150, true);
        assert!(l.fold_level >= last, "w {w}");
        last = l.fold_level;
    }
    assert!(compute(1440, 300, true).fold_level == 0 && compute(1440, 300, true).shown(ClipLabel));
    assert_eq!(compute(480, 300, true).fold_level, 5);
    assert_eq!(compute(1440, 150, true).fold_level, 0);
}

#[test]
fn hiding_the_settings_column_gives_the_waveform_its_width() {
    let (with, without) = (compute(1057, 290, true), compute(1057, 290, false));
    assert!(with.inspector_column && !without.inspector_column);
    assert!(without.wave.w == 1057 && with.wave.w == 1057 - INSPECTOR_W);
    assert!(without.shown(InspectorToggle));
}

#[test]
fn broken_sizes_do_not_crash() {
    for w in [-50, 0, 1, 100, 479] {
        for h in [-5, 0, 1, 40, 109] {
            let l = compute(w, h, true);
            assert!(l.wave.w >= 0 && l.wave.h >= 0 && l.lanes_h >= 0);
        }
    }
}
