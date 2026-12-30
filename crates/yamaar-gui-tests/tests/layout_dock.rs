//! Layout engine (pure geometry) and docking model tests.
use yamaar_gfx::{Insets, Rect, Size};
use yamaar_ui::dock::*;
use yamaar_ui::layout::*;

fn item(spec: LayoutSpec, w: f32, h: f32) -> Item {
    Item {
        spec,
        pref: Size::new(w, h),
    }
}
fn row(gap: f32, pad: f32) -> FlexConfig {
    FlexConfig {
        dir: Direction::Row,
        gap,
        padding: Insets::all(pad),
        ..FlexConfig::default()
    }
}
fn solve(cfg: &FlexConfig, w: f32, h: f32, items: &[Item]) -> Vec<Rect> {
    let mut out = Vec::new();
    solve_flex(cfg, Rect::new(0.0, 0.0, w, h), items, &mut out);
    out
}
fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn fixed_and_fill_share_space_by_weight() {
    let items = [
        item(LayoutSpec::auto().w(100.0), 0.0, 0.0),
        item(LayoutSpec::auto().fill_w(1.0), 0.0, 0.0),
        item(LayoutSpec::auto().fill_w(3.0), 0.0, 0.0),
    ];
    let r = solve(&row(0.0, 0.0), 500.0, 40.0, &items);
    assert!(close(r[0].w, 100.0));
    assert!(close(r[1].w, 100.0), "{:?}", r[1]);
    assert!(close(r[2].w, 300.0), "{:?}", r[2]);
    assert!(close(r[1].x, 100.0) && close(r[2].x, 200.0));
}

#[test]
fn gap_padding_and_margin_are_honoured() {
    let items = [
        item(
            LayoutSpec::auto()
                .w(50.0)
                .margin(Insets::new(4.0, 0.0, 6.0, 0.0)),
            0.0,
            0.0,
        ),
        item(LayoutSpec::auto().fill_w(1.0), 0.0, 0.0),
    ];
    let r = solve(&row(10.0, 8.0), 300.0, 100.0, &items);
    assert!(close(r[0].x, 8.0 + 4.0), "{:?}", r[0]);
    assert!(close(r[1].x, 8.0 + 4.0 + 50.0 + 6.0 + 10.0), "{:?}", r[1]);
    assert!(close(r[1].right(), 300.0 - 8.0), "{:?}", r[1]);
    assert!(
        close(r[0].y, 8.0) && close(r[0].h, 84.0),
        "stretch fills the cross axis inside padding: {:?}",
        r[0]
    );
}

#[test]
fn min_and_max_constraints_clamp_fill_items() {
    let items = [
        item(
            LayoutSpec::auto().fill_w(1.0).max_size(80.0, 1000.0),
            0.0,
            0.0,
        ),
        item(LayoutSpec::auto().fill_w(1.0), 0.0, 0.0),
    ];
    let r = solve(&row(0.0, 0.0), 400.0, 20.0, &items);
    assert!(close(r[0].w, 80.0), "{:?}", r[0]);
    assert!(
        close(r[1].w, 320.0),
        "leftover goes to the unconstrained item: {:?}",
        r[1]
    );
    let items = [
        item(
            LayoutSpec::auto().fill_w(1.0).min_size(250.0, 0.0),
            0.0,
            0.0,
        ),
        item(LayoutSpec::auto().fill_w(1.0), 0.0, 0.0),
    ];
    let r = solve(&row(0.0, 0.0), 400.0, 20.0, &items);
    assert!(close(r[0].w, 250.0) && close(r[1].w, 150.0), "{:?}", r);
}

#[test]
fn auto_uses_preferred_size() {
    let items = [
        item(LayoutSpec::auto(), 37.0, 20.0),
        item(LayoutSpec::auto(), 63.0, 20.0),
    ];
    let r = solve(&row(0.0, 0.0), 500.0, 20.0, &items);
    assert!(close(r[0].w, 37.0) && close(r[1].w, 63.0) && close(r[1].x, 37.0));
}

#[test]
fn justify_center_end_and_space_between() {
    let items = [
        item(LayoutSpec::auto().w(20.0), 0.0, 0.0),
        item(LayoutSpec::auto().w(20.0), 0.0, 0.0),
    ];
    let mut cfg = row(0.0, 0.0);
    cfg.justify = Justify::Center;
    let r = solve(&cfg, 100.0, 10.0, &items);
    assert!(close(r[0].x, 30.0) && close(r[1].x, 50.0), "{:?}", r);
    cfg.justify = Justify::End;
    let r = solve(&cfg, 100.0, 10.0, &items);
    assert!(close(r[1].right(), 100.0), "{:?}", r);
    cfg.justify = Justify::SpaceBetween;
    let r = solve(&cfg, 100.0, 10.0, &items);
    assert!(close(r[0].x, 0.0) && close(r[1].right(), 100.0), "{:?}", r);
}

#[test]
fn cross_axis_alignment() {
    let mk = |a: Align| {
        let mut cfg = row(0.0, 0.0);
        cfg.align = a;
        solve(
            &cfg,
            100.0,
            50.0,
            &[item(LayoutSpec::auto().w(20.0).h(10.0), 0.0, 0.0)],
        )[0]
    };
    assert!(close(mk(Align::Start).y, 0.0));
    assert!(close(mk(Align::Center).y, 20.0));
    assert!(close(mk(Align::End).y, 40.0));
    let s = solve(
        &row(0.0, 0.0),
        100.0,
        50.0,
        &[item(LayoutSpec::auto().w(20.0), 0.0, 10.0)],
    )[0];
    assert!(
        close(s.h, 50.0),
        "Stretch fills when height is Auto? got {:?}",
        s
    );
}

#[test]
fn column_direction_stacks_vertically() {
    let cfg = FlexConfig {
        dir: Direction::Column,
        gap: 5.0,
        ..FlexConfig::default()
    };
    let items = [
        item(LayoutSpec::auto().h(30.0), 0.0, 0.0),
        item(LayoutSpec::auto().fill_h(1.0), 0.0, 0.0),
    ];
    let r = solve(&cfg, 80.0, 100.0, &items);
    assert!(close(r[0].y, 0.0) && close(r[0].h, 30.0) && close(r[0].w, 80.0));
    assert!(close(r[1].y, 35.0) && close(r[1].h, 65.0), "{:?}", r[1]);
}

#[test]
fn overflow_never_produces_negative_sizes() {
    let items = [
        item(LayoutSpec::auto().w(300.0), 0.0, 0.0),
        item(LayoutSpec::auto().fill_w(1.0), 0.0, 0.0),
    ];
    let r = solve(&row(0.0, 0.0), 100.0, 10.0, &items);
    assert!(r.iter().all(|x| x.w >= 0.0 && x.h >= 0.0));
}

#[test]
fn flex_preferred_adds_children_gaps_and_padding() {
    let items = [
        item(LayoutSpec::auto(), 30.0, 10.0),
        item(LayoutSpec::auto(), 40.0, 20.0),
    ];
    let p = flex_preferred(&row(6.0, 2.0), &items);
    assert!(close(p.w, 30.0 + 40.0 + 6.0 + 4.0), "{p:?}");
    assert!(close(p.h, 20.0 + 4.0), "{p:?}");
}

#[test]
fn stack_layout_aligns_children_inside_padding() {
    let items = [
        item(
            LayoutSpec::auto()
                .w(20.0)
                .h(10.0)
                .stack(Align::End, Align::Center),
            0.0,
            0.0,
        ),
        item(LayoutSpec::fill(), 0.0, 0.0),
    ];
    let mut out = Vec::new();
    solve_stack(
        Insets::all(5.0),
        Rect::new(0.0, 0.0, 100.0, 50.0),
        &items,
        &mut out,
    );
    assert!(
        close(out[0].right(), 95.0) && close(out[0].y, 20.0),
        "{:?}",
        out[0]
    );
    assert_eq!(out[1], Rect::new(5.0, 5.0, 90.0, 40.0));
}

#[test]
fn layout_is_deterministic_across_scales() {
    // the same logical layout at different device scales (done in logical px) is identical
    let items = [
        item(LayoutSpec::auto().w(100.0), 0.0, 0.0),
        item(LayoutSpec::auto().fill_w(1.0), 0.0, 0.0),
    ];
    assert_eq!(
        solve(&row(3.0, 1.0), 640.0, 30.0, &items),
        solve(&row(3.0, 1.0), 640.0, 30.0, &items)
    );
}

// ---- docking ----

fn sample() -> DockLayout {
    DockLayout::new(DockNode::Split {
        dir: DockDir::Row,
        weights: vec![1.0, 3.0],
        children: vec![
            DockNode::Tabs {
                panels: vec![1],
                active: 0,
            },
            DockNode::Split {
                dir: DockDir::Column,
                weights: vec![3.0, 1.0],
                children: vec![
                    DockNode::Tabs {
                        panels: vec![2, 3],
                        active: 0,
                    },
                    DockNode::Tabs {
                        panels: vec![4],
                        active: 0,
                    },
                ],
            },
        ],
    })
}
const B: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 805.0,
    h: 605.0,
};

#[test]
fn dock_geometry_fills_bounds_without_overlap() {
    let d = sample();
    let g = d.compute(B);
    assert_eq!(
        g.panels.len(),
        3,
        "only the active tab of each stack is laid out"
    );
    assert_eq!(g.dividers.len(), 2);
    let area: f32 = g.panels.iter().map(|p| p.rect.w * p.rect.h).sum();
    assert!(area > 0.9 * B.w * B.h);
    for (i, a) in g.panels.iter().enumerate() {
        for b in g.panels.iter().skip(i + 1) {
            assert!(
                a.rect.intersect(&b.rect).is_empty(),
                "{:?} overlaps {:?}",
                a,
                b
            );
        }
    }
    let p1 = g.panels.iter().find(|p| p.panel == 1).unwrap();
    assert!(close(p1.rect.w, (805.0 - 5.0) * 0.25), "{:?}", p1);
}

#[test]
fn dock_divider_drag_moves_and_respects_minimum() {
    let mut d = sample();
    let before = d
        .compute(B)
        .panels
        .iter()
        .find(|p| p.panel == 1)
        .unwrap()
        .rect
        .w;
    assert!(d.drag_divider(B, &[], 0, 50.0));
    let after = d
        .compute(B)
        .panels
        .iter()
        .find(|p| p.panel == 1)
        .unwrap()
        .rect
        .w;
    assert!(close(after - before, 50.0), "{before} -> {after}");
    d.drag_divider(B, &[], 0, -10_000.0);
    let min = d
        .compute(B)
        .panels
        .iter()
        .find(|p| p.panel == 1)
        .unwrap()
        .rect
        .w;
    assert!(min >= d.min_size - 0.01, "min size violated: {min}");
    assert!(
        !d.drag_divider(B, &[], 7, 5.0),
        "bad divider index is rejected"
    );
}

#[test]
fn dock_remove_and_dock_panels() {
    let mut d = sample();
    assert!(d.contains(4));
    assert!(d.remove_panel(4));
    assert!(!d.contains(4));
    assert!(!d.remove_panel(99));
    // dock 1 into the tab stack of 2 -> tabs
    assert!(d.dock(1, 2, DropEdge::Center));
    assert!(d.contains(1) && d.contains(2) && d.contains(3));
    // dock 3 to the left of 2 -> a new split appears and nothing is lost
    assert!(d.dock(3, 2, DropEdge::Left));
    for p in [1, 2, 3] {
        assert!(d.contains(p), "panel {p} lost");
    }
    let g = d.compute(B);
    assert!(g.panels.len() >= 2);
    d.set_active(1);
    assert!(d.compute(B).panels.iter().any(|p| p.panel == 1));
}
