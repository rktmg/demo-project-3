//! Hot-path allocation check: after a warm-up, painting frames must not allocate. A counting global allocator measures it.
//! (Event handling is measured and reported separately; it is allowed a small, bounded number of allocations.)
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use yamaar_app::gui::Shell;
use yamaar_gfx::{Canvas, Color, Path, Point, Rect, Weight};
use yamaar_ui::{Event, Theme};

struct Counting;
thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if ARMED.with(|a| a.get()) {
            COUNT.with(|c| c.set(c.get() + 1));
        }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if ARMED.with(|a| a.get()) {
            COUNT.with(|c| c.set(c.get() + 1));
        }
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Counting = Counting;

fn allocations_during(f: impl FnOnce()) -> u64 {
    COUNT.with(|c| c.set(0));
    ARMED.with(|a| a.set(true));
    f();
    ARMED.with(|a| a.set(false));
    COUNT.with(|c| c.get())
}

#[test]
fn canvas_primitives_do_not_allocate_in_steady_state() {
    let mut c = Canvas::new(400, 300, 1.5);
    let mut path = Path::new();
    path.move_to(10.0, 10.0);
    path.line_to(80.0, 20.0);
    path.quad_to(100.0, 60.0, 40.0, 70.0);
    path.close();
    let frame = |c: &mut Canvas| {
        c.begin_frame(None);
        c.clear(Color::rgb(20, 22, 26));
        c.save();
        c.clip_rect(Rect::new(5.0, 5.0, 250.0, 180.0));
        c.fill_rounded_rect(
            Rect::new(10.0, 10.0, 120.0, 60.0),
            8.0,
            Color::rgb(60, 120, 200),
        );
        c.stroke_rounded_rect(Rect::new(10.0, 10.0, 120.0, 60.0), 8.0, 1.0, Color::WHITE);
        c.draw_line(
            Point::new(0.0, 0.0),
            Point::new(200.0, 120.0),
            2.0,
            Color::WHITE,
        );
        c.fill_circle(Point::new(100.0, 100.0), 20.0, Color::rgb(200, 50, 50));
        c.stroke_arc(
            Point::new(150.0, 100.0),
            18.0,
            0.5,
            4.0,
            3.0,
            Color::rgb(50, 200, 50),
        );
        c.fill_path(&path, Color::rgb(240, 200, 60));
        c.stroke_path(&path, 2.0, Color::WHITE);
        c.draw_text(
            "Steady state 0123",
            12.0,
            90.0,
            13.0,
            Weight::Regular,
            Color::WHITE,
        );
        c.begin_layer(Rect::new(20.0, 20.0, 100.0, 80.0));
        c.fill_rect(
            Rect::new(20.0, 20.0, 100.0, 80.0),
            Color::rgb(255, 255, 255),
        );
        c.end_layer(0.5);
        c.restore();
    };
    for _ in 0..3 {
        frame(&mut c); // warm-up grows the scratch buffers and the layer pool
    }
    let n = allocations_during(|| {
        for _ in 0..20 {
            frame(&mut c);
        }
    });
    assert_eq!(
        n, 0,
        "the renderer allocated {n} times in 20 steady-state frames"
    );
}

#[test]
fn full_demo_paint_does_not_allocate_after_warmup() {
    let mut s = Shell::headless(1280, 800, 1.0, Theme::studio());
    s.render();
    // exercise a few interactions first so every lazily-grown buffer is at its high-water mark
    for i in 0..6 {
        s.tick_to(100.0 + i as f64 * 40.0);
        s.render();
    }
    s.ui.invalidate_all();
    s.render();
    s.ui.invalidate_all();
    let n = allocations_during(|| {
        s.render();
    });
    assert_eq!(n, 0, "painting the whole demo window allocated {n} times");
}

#[test]
fn hover_event_plus_partial_repaint_allocations_are_bounded() {
    let mut s = Shell::headless(1280, 800, 1.0, Theme::studio());
    s.render();
    let a = s.ui.rect(s.demo.ids.play).center();
    let b = s.ui.rect(s.demo.ids.record).center();
    for _ in 0..4 {
        s.feed(&Event::MouseMove { pos: a });
        s.render();
        s.feed(&Event::MouseMove { pos: b });
        s.render();
    }
    let n = allocations_during(|| {
        for _ in 0..10 {
            s.feed(&Event::MouseMove { pos: a });
            s.render();
            s.feed(&Event::MouseMove { pos: b });
            s.render();
        }
    });
    println!("hover path: {n} allocations over 20 events+frames");
    assert!(n <= 20 * 4, "hover path allocates too much: {n}");
}
