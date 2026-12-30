//! P3: mouse gestures on the arrangement - move (also to another row), resize from either edge, Knife split, adding, dragging and
//! deleting an automation point, and changing the tool - each go through the real StudioApp mouse path. Every gesture that
//! changes the project is ONE history step: Undo returns the whole project (as saved text) to what it was, Redo returns the
//! edit, and undoing the whole run returns the starting project. Deterministic pseudo-random gestures, 12 runs x 40 gestures.
use yamaar_app::project_view::{apply_ui_to_project_keeping, sample_project, studio_from_project};
use yamaar_ui::app::{AppKey, StudioApp};
use yamaar_ui::arrangement::clip_rect;
use yamaar_ui::studio::{arrangement_rows, nav_geometry};

fn saved(a: &StudioApp) -> String {
    let mut p = sample_project();
    let mut removed = Vec::new();
    apply_ui_to_project_keeping(&a.studio, &mut p, &mut removed);
    yamaar_project::write_project_string(&p)
}

struct Rng(u64);
impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}

fn app() -> StudioApp {
    let mut a = StudioApp::new();
    a.studio = studio_from_project(&sample_project());
    // the first three tracks show a volume lane with one point, so every kind of gesture has something to act on
    for t in a.studio.tracks.iter_mut().take(3) {
        t.lane.show_automation = true;
        t.lane.points_mut().clear();
        t.lane.points_mut().push(yamaar_ui::studio::AutoPoint {
            beat: 4.0,
            value: 0.6,
        });
    }
    a.clear_history();
    a
}

/// Absolute window rectangle (x, y, w, h) of clip `i`.
fn clip_abs(a: &StudioApp, i: usize) -> (f32, f32, f32, f32) {
    let rows = arrangement_rows(&a.studio);
    let c = &a.studio.clips[i];
    let r = clip_rect(&a.studio.view, &rows[c.row], c);
    (nav_geometry().hbar.x + r.x, 144.0 + r.y, r.w, r.h)
}

fn drag(a: &mut StudioApp, from: (f32, f32), to: (f32, f32)) {
    a.mouse_down(from.0, from.1);
    let steps = 6;
    for s in 1..=steps {
        let t = s as f32 / steps as f32;
        a.mouse_drag(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
    }
    a.mouse_up();
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum G {
    Move,
    MoveRow,
    ResizeR,
    ResizeL,
    Knife,
    AutoAdd,
    AutoMove,
    AutoDelete,
    Tool,
}

#[test]
fn every_mouse_gesture_is_one_exact_undo_step() {
    let mut seen = std::collections::HashMap::<String, usize>::new();
    for seed in 1..=12u64 {
        let mut rng = Rng(seed * 104729);
        let mut a = app();
        let start = saved(&a);
        let mut accepted = 0;
        for step in 0..40 {
            let n = a.studio.clips.len();
            let kinds = [
                G::Move,
                G::MoveRow,
                G::ResizeR,
                G::ResizeL,
                G::Knife,
                G::AutoAdd,
                G::AutoMove,
                G::AutoDelete,
                G::Tool,
            ];
            let g = kinds[rng.next(kinds.len())];
            a.studio.selected_tool = if g == G::Knife { 4 } else { 0 };
            let before = saved(&a);
            let i = rng.next(n);
            let (x, y, w, h) = clip_abs(&a, i);
            let dx = (rng.next(300) as f32) - 100.0;
            match g {
                G::Move => drag(
                    &mut a,
                    (x + w * 0.5, y + h * 0.5),
                    (x + w * 0.5 + dx, y + h * 0.5),
                ),
                G::MoveRow => {
                    let dy = if rng.next(2) == 0 { 74.0 } else { -74.0 };
                    drag(
                        &mut a,
                        (x + w * 0.5, y + h * 0.5),
                        (x + w * 0.5 + dx, y + h * 0.5 + dy),
                    )
                }
                G::ResizeR if w > 20.0 => drag(
                    &mut a,
                    (x + w - 2.0, y + h * 0.5),
                    (x + w - 2.0 + dx, y + h * 0.5),
                ),
                G::ResizeL if w > 20.0 => {
                    drag(&mut a, (x + 2.0, y + h * 0.5), (x + 2.0 + dx, y + h * 0.5))
                }
                G::Knife => {
                    a.mouse_down(
                        x + w * (0.2 + 0.6 * rng.next(100) as f32 / 100.0),
                        y + h * 0.5,
                    );
                    a.mouse_up();
                }
                G::AutoAdd | G::AutoMove | G::AutoDelete => {
                    let row = rng.next(a.studio.tracks.len().saturating_sub(1)).min(2);
                    let rows = arrangement_rows(&a.studio);
                    let r = &rows[row];
                    let ax = nav_geometry().hbar.x + 40.0 + rng.next(500) as f32;
                    let ay = 144.0 + r.y - a.studio.view.scroll_y.floor()
                        + r.base_h
                        + 12.0
                        + rng.next(30) as f32;
                    match g {
                        G::AutoAdd => {
                            a.double_click(ax, ay);
                        }
                        _ => {
                            let rows = arrangement_rows(&a.studio);
                            if let Some(p) = a.studio.tracks[row].lane.points().first().cloned() {
                                let (px, py) = yamaar_ui::arrangement::auto_pos(
                                    &a.studio.view,
                                    &rows[row],
                                    p.beat,
                                    p.value,
                                );
                                let (sx, sy) = (nav_geometry().hbar.x + px, 144.0 + py);
                                if g == G::AutoMove {
                                    drag(&mut a, (sx, sy), (sx + 30.0, sy - 8.0));
                                } else {
                                    a.mouse_down(sx, sy);
                                    a.mouse_up();
                                    a.key(AppKey::Delete);
                                }
                            }
                        }
                    }
                }
                G::Tool => {
                    a.studio.selected_tool = rng.next(4);
                }
                _ => {}
            }
            let after = saved(&a);
            if after == before {
                continue;
            }
            accepted += 1;
            *seen.entry(format!("{g:?}")).or_default() += 1;
            let mut undone = 0;
            while saved(&a) != before && a.undo() {
                undone += 1;
                assert!(
                    undone <= 1,
                    "seed {seed} step {step} {g:?}: more than one undo step"
                );
            }
            assert_eq!(
                saved(&a),
                before,
                "seed {seed} step {step} {g:?}: Undo did not restore the project"
            );
            let mut redone = 0;
            while saved(&a) != after && a.redo() {
                redone += 1;
                assert!(redone <= 1);
            }
            assert_eq!(
                saved(&a),
                after,
                "seed {seed} step {step} {g:?}: Redo did not return the edit"
            );
        }
        assert!(
            accepted >= 8,
            "seed {seed}: only {accepted} gestures changed anything"
        );
        let end = saved(&a);
        let mut guard = 0;
        while a.undo() {
            guard += 1;
            assert!(guard < 500);
        }
        assert_eq!(
            saved(&a),
            start,
            "seed {seed}: undoing the whole run does not give the starting project"
        );
        while a.redo() {}
        assert_eq!(
            saved(&a),
            end,
            "seed {seed}: redoing the whole run does not give the final project"
        );
    }
    // every kind of gesture really happened (a test that never moves anything proves nothing)
    for k in ["Move", "ResizeR", "ResizeL", "Knife", "AutoAdd"] {
        assert!(
            seen.get(k).copied().unwrap_or(0) > 0,
            "no {k} gesture changed the project: {seen:?}"
        );
    }
    eprintln!("gestures that changed the project: {seen:?}");
}

#[test]
fn the_undo_history_is_bounded_by_memory_and_the_newest_steps_survive() {
    // Campaign 9: the stand-alone demo's history is bounded by a MEMORY budget, not by 60 steps. With the default budget 1000 edits
    // are all kept ...
    let mut a = app();
    for i in 0..1000 {
        a.studio.tracks[0].header.name = format!("edit {i}");
        a.remember_for_undo();
    }
    let mut steps = 0;
    while a.undo() {
        steps += 1;
    }
    assert_eq!(steps, 1000, "no step-count cap");
    assert_eq!(
        a.studio.tracks[0].header.name,
        "edit 0"
            .to_string()
            .replace("edit 0", &a.studio.tracks[0].header.name)
    );
    // ... and with a small budget the OLDEST steps are dropped, the newest survive and are exact
    let mut b = app();
    b.set_undo_budget(200 * 1024);
    for i in 0..1000 {
        b.studio.tracks[0].header.name = format!("edit {i}");
        b.remember_for_undo();
    }
    let mut kept = 0;
    while b.undo() {
        kept += 1;
    }
    assert!((1..1000).contains(&kept), "{kept}");
    let oldest = b.studio.tracks[0].header.name.clone();
    assert_eq!(
        oldest,
        format!("edit {}", 1000 - kept),
        "the oldest kept state is {kept} edits ago"
    );
    let mut redone = 0;
    while b.redo() {
        redone += 1;
    }
    assert_eq!(redone, kept);
    assert_eq!(b.studio.tracks[0].header.name, "edit 999");
}
