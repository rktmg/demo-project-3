//! CP07 / F0: the original's measured bounds, loaded as an oracle, agree with the design-system constants.
use yamaar_gui_tests::spec;
use yamaar_ui::palette::{ctl, dim};

#[test]
fn oracle_has_three_sizes_and_all_controls() {
    assert_eq!(spec::load().len(), 386);
    for s in [(1100, 700), (1480, 900), (1920, 1080)] {
        assert!(spec::at(s).len() > 100, "{s:?}");
    }
}

#[test]
fn transport_and_header_sizes_match_design_system() {
    let es = spec::at((1480, 900));
    // transport plates are 34 x 34 (ctl::RAIL), they sit inside the 52 px header
    for name in ["Play / pause", "Pause", "Stop"] {
        let e = spec::find(&es, name);
        assert_eq!((e.w, e.h), (ctl::RAIL, ctl::RAIL), "{name}");
        assert!(e.y + e.h <= dim::HEADER_H);
    }
    let rec = spec::find(&es, "Record the armed");
    assert_eq!((rec.w, rec.h), (34, 34));
    // file-group buttons 30 x 32, vertically centred in the header
    let open = spec::find(&es, "Open project");
    assert_eq!((open.w, open.h, open.y), (30, 32, 10));
}

#[test]
fn browser_chips_are_30_high_on_a_31_pitch_and_do_not_move_with_window_size() {
    for s in [(1100, 700), (1480, 900), (1920, 1080)] {
        let es = spec::at(s);
        let chips: Vec<_> = es.iter().filter(|e| e.kind.contains("Chip")).collect();
        assert_eq!(chips.len(), 12, "{s:?}");
        for (i, c) in chips.iter().enumerate() {
            assert_eq!((c.x, c.w, c.h), (52, 260, 30));
            assert_eq!(c.y, 131 + 31 * i as i32);
        }
        // the rail starts after the 44 px rail edge: rail button x=5, w=34
        let b = spec::find(&es, "Browser");
        assert_eq!((b.x, b.w, b.h), (5, 34, 34));
    }
}
